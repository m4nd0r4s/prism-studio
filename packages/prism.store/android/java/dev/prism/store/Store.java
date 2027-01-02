package dev.prism.store;

import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import com.android.billingclient.api.AcknowledgePurchaseParams;
import com.android.billingclient.api.BillingClient;
import com.android.billingclient.api.BillingClient.BillingResponseCode;
import com.android.billingclient.api.BillingClient.ProductType;
import com.android.billingclient.api.BillingClientStateListener;
import com.android.billingclient.api.BillingFlowParams;
import com.android.billingclient.api.BillingResult;
import com.android.billingclient.api.ConsumeParams;
import com.android.billingclient.api.PendingPurchasesParams;
import com.android.billingclient.api.ProductDetails;
import com.android.billingclient.api.Purchase;
import com.android.billingclient.api.QueryProductDetailsParams;
import com.android.billingclient.api.QueryPurchasesParams;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The purchases of prism.store. The game (Rust, on its own thread) calls these methods and asks for
 * the state every frame; the Play Store is talked to on the UI thread.
 */
public final class Store {
    private static final String TAG = "PrismStore";
    private static final long RETRY = 30_000;

    private static final Handler ui = new Handler(Looper.getMainLooper());
    /** What the game sells: the id, and whether it is used up. */
    private static final Map<String, Boolean> sold = new ConcurrentHashMap<>();
    private static final Map<String, ProductDetails> details = new ConcurrentHashMap<>();
    /** Paid for and not used up: the id and the purchase. */
    private static final Map<String, Purchase> paid = new ConcurrentHashMap<>();

    /** Given since the game started: an answer of the store that is older than that does not bring them back. */
    private static final Set<String> gone = ConcurrentHashMap.newKeySet();

    private static volatile int state; // 0 off, 1 starting, 2 ready, 3 no store
    private static volatile boolean open;
    private static volatile String result = "";
    private static BillingClient client;
    private static SharedPreferences memory;

    private static final Runnable again = Store::tryAgain;

    private Store() {}

    /** `goods` is `id` (kept) or `id*` (used up), with commas. */
    public static void start(Activity activity, String goods) {
        for (String g : goods.split(",")) {
            if (g.isEmpty()) continue;
            boolean used = g.endsWith("*");
            sold.put(used ? g.substring(0, g.length() - 1) : g, used);
        }
        if (state != 0) return;
        state = 1;
        memory = activity.getSharedPreferences("prism.store", Context.MODE_PRIVATE);
        ui.post(() -> {
            client = BillingClient.newBuilder(activity.getApplicationContext())
                    .setListener((r, purchases) -> bought(r, purchases))
                    .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
                    .enableAutoServiceReconnection()
                    .build();
            connect();
        });
    }

    private static void connect() {
        client.startConnection(new BillingClientStateListener() {
            @Override
            public void onBillingSetupFinished(BillingResult r) {
                if (r.getResponseCode() == BillingResponseCode.OK) {
                    load();
                } else {
                    fail("setup", r);
                }
            }

            @Override
            public void onBillingServiceDisconnected() {} // the client connects again by itself
        });
    }

    /** No store now: it is tried again later (the network came back, somebody signed in). */
    private static void fail(String what, BillingResult r) {
        Log.w(TAG, what + ": " + r.getResponseCode() + " " + r.getDebugMessage());
        if (state == 2) return;
        state = 3;
        // (the client tells every one of its own tries: one of ours is enough)
        ui.removeCallbacks(again);
        ui.postDelayed(again, RETRY);
    }

    private static void tryAgain() {
        if (state == 2) return;
        if (client.isReady()) {
            load();
        } else {
            connect();
        }
    }

    private static void load() {
        List<QueryProductDetailsParams.Product> ask = new ArrayList<>();
        for (String id : sold.keySet()) {
            ask.add(QueryProductDetailsParams.Product.newBuilder()
                    .setProductId(id).setProductType(ProductType.INAPP).build());
        }
        if (ask.isEmpty()) {
            state = 2;
            return;
        }
        client.queryProductDetailsAsync(
                QueryProductDetailsParams.newBuilder().setProductList(ask).build(),
                (r, found) -> ui.post(() -> {
                    if (r.getResponseCode() != BillingResponseCode.OK) {
                        fail("products", r);
                        return;
                    }
                    for (ProductDetails d : found.getProductDetailsList()) details.put(d.getProductId(), d);
                    for (String id : sold.keySet()) {
                        if (!details.containsKey(id)) Log.w(TAG, "the Play Console has no active product `" + id + "`");
                    }
                    refresh();
                }));
    }

    /** What the player has: also what was bought on another phone, paid later, or given back. */
    private static void refresh() {
        client.queryPurchasesAsync(
                QueryPurchasesParams.newBuilder().setProductType(ProductType.INAPP).build(),
                (r, purchases) -> ui.post(() -> {
                    if (r.getResponseCode() != BillingResponseCode.OK) {
                        fail("purchases", r);
                        return;
                    }
                    Set<String> have = new HashSet<>();
                    for (Purchase p : purchases) have.addAll(take(p));
                    paid.keySet().retainAll(have);
                    remember();
                    state = 2;
                }));
    }

    /** The player came back to the game, or asks for what was bought before. */
    public static void restore() {
        ui.post(() -> {
            if (client != null && client.isReady()) refresh();
        });
    }

    /** The ids of a purchase that is paid. */
    private static List<String> take(Purchase p) {
        List<String> got = new ArrayList<>();
        // a pending one is paid in a shop, days later: nothing is given before that
        if (p.getPurchaseState() != Purchase.PurchaseState.PURCHASED) return got;
        for (String id : products(p)) {
            Boolean used = sold.get(id);
            if (used == null) continue;
            if (used && gone.contains(p.getPurchaseToken())) continue;
            if (used && memory.getBoolean("given." + p.getPurchaseToken(), false)) {
                consume(p); // it was given, and the store did not hear it
                continue;
            }
            paid.put(id, p);
            got.add(id);
            if (!used && !p.isAcknowledged()) {
                // not said within three days, the money goes back
                client.acknowledgePurchase(
                        AcknowledgePurchaseParams.newBuilder().setPurchaseToken(p.getPurchaseToken()).build(),
                        r -> {
                            if (r.getResponseCode() != BillingResponseCode.OK) {
                                Log.w(TAG, "acknowledge: " + r.getDebugMessage() + " (again at the next start)");
                            }
                        });
            }
        }
        return got;
    }

    @SuppressWarnings("deprecation")
    private static List<String> products(Purchase p) {
        return p.getProducts();
    }

    private static void bought(BillingResult r, List<Purchase> purchases) {
        ui.post(() -> {
            String end = "failed";
            if (r.getResponseCode() == BillingResponseCode.OK && purchases != null) {
                end = "pending";
                for (Purchase p : purchases) {
                    if (!take(p).isEmpty()) end = "bought";
                }
                remember();
            } else if (r.getResponseCode() == BillingResponseCode.USER_CANCELED) {
                end = "cancelled";
            } else if (r.getResponseCode() == BillingResponseCode.ITEM_ALREADY_OWNED) {
                end = "bought";
                refresh();
            } else {
                Log.w(TAG, "buy: " + r.getResponseCode() + " " + r.getDebugMessage());
            }
            // one that was paid later comes without a sheet: `owns` and `paid` have it
            if (open) result = end;
            open = false;
        });
    }

    /** What is kept is known at the next start before the store has answered, and without a network. */
    private static void remember() {
        Set<String> kept = new HashSet<>();
        for (String id : paid.keySet()) {
            if (Boolean.FALSE.equals(sold.get(id))) kept.add(id);
        }
        memory.edit().putStringSet("kept", kept).apply();
    }

    public static int state() {
        return state;
    }

    public static boolean isOpen() {
        return open;
    }

    public static String takeResult() {
        String r = result;
        if (!r.isEmpty()) result = "";
        return r;
    }

    private static ProductDetails.OneTimePurchaseOfferDetails offer(ProductDetails d) {
        List<ProductDetails.OneTimePurchaseOfferDetails> all = d.getOneTimePurchaseOfferDetailsList();
        return all == null || all.isEmpty() ? d.getOneTimePurchaseOfferDetails() : all.get(0);
    }

    /** With the currency of the player, as the store writes it. */
    public static String price(String id) {
        ProductDetails d = details.get(id);
        ProductDetails.OneTimePurchaseOfferDetails o = d == null ? null : offer(d);
        return o == null ? "" : o.getFormattedPrice();
    }

    public static String title(String id) {
        ProductDetails d = details.get(id);
        return d == null ? "" : d.getName();
    }

    public static boolean owns(Activity activity, String id) {
        if (Boolean.TRUE.equals(sold.get(id))) return false;
        if (paid.containsKey(id)) return true;
        return state != 2 && activity.getSharedPreferences("prism.store", Context.MODE_PRIVATE)
                .getStringSet("kept", new HashSet<>()).contains(id);
    }

    /** Opens the sheet of the store over the game. */
    public static boolean buy(Activity activity, String id) {
        ProductDetails d = details.get(id);
        ProductDetails.OneTimePurchaseOfferDetails o = d == null ? null : offer(d);
        if (state != 2 || open || o == null || paid.containsKey(id)) return false;
        open = true;
        result = "";
        ui.post(() -> {
            BillingFlowParams.ProductDetailsParams.Builder p =
                    BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(d);
            String token = o.getOfferToken();
            if (token != null && !token.isEmpty()) p.setOfferToken(token);
            BillingResult r = client.launchBillingFlow(activity, BillingFlowParams.newBuilder()
                    .setProductDetailsParamsList(List.of(p.build())).build());
            if (r.getResponseCode() != BillingResponseCode.OK && open) bought(r, null);
        });
        return true;
    }

    /** Something that is used up, paid for and not given yet; empty when there is none. */
    public static String paid() {
        for (String id : paid.keySet()) {
            if (Boolean.TRUE.equals(sold.get(id))) return id;
        }
        return "";
    }

    /** The game gave it: it can be bought again. */
    public static boolean given(String id) {
        if (!Boolean.TRUE.equals(sold.get(id))) return false;
        Purchase p = paid.remove(id);
        if (p == null) return false;
        gone.add(p.getPurchaseToken());
        // written down first: without a network the store hears it later, and it is not given twice
        memory.edit().putBoolean("given." + p.getPurchaseToken(), true).commit();
        ui.post(() -> consume(p));
        return true;
    }

    private static void consume(Purchase p) {
        client.consumeAsync(ConsumeParams.newBuilder().setPurchaseToken(p.getPurchaseToken()).build(), (r, token) -> {
            int code = r.getResponseCode();
            if (code == BillingResponseCode.OK || code == BillingResponseCode.ITEM_NOT_OWNED) {
                memory.edit().remove("given." + token).apply();
            } else {
                Log.w(TAG, "consume: " + code + " " + r.getDebugMessage() + " (again at the next start)");
            }
        });
    }
}
