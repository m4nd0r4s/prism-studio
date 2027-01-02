package dev.prism.ads;

import android.app.Activity;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.Gravity;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import com.google.android.gms.ads.AdError;
import com.google.android.gms.ads.AdListener;
import com.google.android.gms.ads.AdRequest;
import com.google.android.gms.ads.AdSize;
import com.google.android.gms.ads.AdView;
import com.google.android.gms.ads.AgeRestrictedTreatment;
import com.google.android.gms.ads.FullScreenContentCallback;
import com.google.android.gms.ads.LoadAdError;
import com.google.android.gms.ads.MobileAds;
import com.google.android.gms.ads.RequestConfiguration;
import com.google.android.gms.ads.interstitial.InterstitialAd;
import com.google.android.gms.ads.interstitial.InterstitialAdLoadCallback;
import com.google.android.gms.ads.rewarded.RewardedAd;
import com.google.android.gms.ads.rewarded.RewardedAdLoadCallback;
import com.google.android.ump.ConsentDebugSettings;
import com.google.android.ump.ConsentInformation;
import com.google.android.ump.ConsentRequestParameters;
import com.google.android.ump.UserMessagingPlatform;

/**
 * The ads of prism.ads. The game (Rust, on its own thread) calls these methods and asks for the
 * state every frame; everything of the ad network happens on the UI thread.
 */
public final class Ads {
    private static final String TAG = "PrismAds";
    private static final int REWARDED = 0;
    private static final int INTERSTITIAL = 1;
    /** An ad is good for an hour. */
    private static final long FRESH = 55 * 60 * 1000;
    private static final long[] RETRY = {5_000, 15_000, 60_000, 300_000};

    private static final Handler ui = new Handler(Looper.getMainLooper());
    private static final Slot[] slots = {new Slot(REWARDED), new Slot(INTERSTITIAL)};

    private static volatile int state; // 0 off, 1 starting, 2 ready, 3 no consent
    private static volatile boolean showing;
    private static volatile boolean privacy;
    private static volatile int bannerHeight;
    private static boolean initialized;
    private static AdView banner;
    private static String bannerWanted;
    private static boolean bannerTop;

    private Ads() {}

    /** One sort of full-screen ad. */
    private static final class Slot {
        final int kind;
        String unit;
        Object ad;
        boolean loading;
        int failures;
        volatile long loadedAt;
        volatile String result;

        Slot(int kind) {
            this.kind = kind;
        }

        void drop() {
            ad = null;
            loadedAt = 0;
        }
    }

    /** Asks for consent where that is the law, then starts the network. */
    public static void start(Activity activity, String audience, String rating, boolean europe) {
        if (state == 1 || state == 2) return;
        state = 1;
        ui.post(() -> {
            RequestConfiguration.Builder c = MobileAds.getRequestConfiguration().toBuilder();
            if (audience.equals("child")) {
                c.setAgeRestrictedTreatment(AgeRestrictedTreatment.CHILD);
            } else if (audience.equals("teen")) {
                c.setAgeRestrictedTreatment(AgeRestrictedTreatment.TEEN);
            }
            if (!rating.isEmpty()) c.setMaxAdContentRating(rating);
            MobileAds.setRequestConfiguration(c.build());

            ConsentInformation info = UserMessagingPlatform.getConsentInformation(activity);
            ConsentRequestParameters.Builder q = new ConsentRequestParameters.Builder()
                    .setTagForUnderAgeOfConsent(audience.equals("child"));
            if (europe) {
                // only an emulator is believed; it is asked again each time
                info.reset();
                q.setConsentDebugSettings(new ConsentDebugSettings.Builder(activity)
                        .setDebugGeography(ConsentDebugSettings.DebugGeography.DEBUG_GEOGRAPHY_EEA)
                        .build());
            }
            ConsentRequestParameters ask = q.build();
            info.requestConsentInfoUpdate(activity, ask,
                    () -> UserMessagingPlatform.loadAndShowConsentFormIfRequired(activity, e -> {
                        if (e != null) Log.w(TAG, "consent form: " + e.getMessage());
                        consented(activity, info);
                    }),
                    e -> {
                        // no network, or no form set up: what was answered last time counts
                        Log.w(TAG, "consent: " + e.getMessage());
                        consented(activity, info);
                    });
        });
    }

    private static void consented(Activity activity, ConsentInformation info) {
        privacy = info.getPrivacyOptionsRequirementStatus()
                == ConsentInformation.PrivacyOptionsRequirementStatus.REQUIRED;
        if (!info.canRequestAds()) {
            Log.w(TAG, "no consent: no ads");
            state = 3;
            return;
        }
        if (initialized) {
            state = 2;
            return;
        }
        initialized = true;
        new Thread(() -> MobileAds.initialize(activity, status -> ui.post(() -> {
            state = 2;
            for (Slot s : slots) load(activity, s);
            if (bannerWanted != null) makeBanner(activity);
        }))).start();
    }

    public static int state() {
        return state;
    }

    /** Gets an ad of this sort now, and again after each one that was shown. */
    public static void prepare(Activity activity, int kind, String unit) {
        ui.post(() -> {
            Slot s = slots[kind];
            if (!unit.equals(s.unit)) s.drop();
            s.unit = unit;
            load(activity, s);
        });
    }

    private static void load(Activity activity, Slot s) {
        if (state != 2 || s.unit == null || s.loading || (s.ad != null && fresh(s))) return;
        s.loading = true;
        s.drop();
        AdRequest request = new AdRequest.Builder().build();
        if (s.kind == REWARDED) {
            RewardedAd.load(activity, s.unit, request, new RewardedAdLoadCallback() {
                @Override
                public void onAdLoaded(RewardedAd ad) {
                    loaded(s, ad);
                }

                @Override
                public void onAdFailedToLoad(LoadAdError e) {
                    failed(activity, s, e);
                }
            });
        } else {
            InterstitialAd.load(activity, s.unit, request, new InterstitialAdLoadCallback() {
                @Override
                public void onAdLoaded(InterstitialAd ad) {
                    loaded(s, ad);
                }

                @Override
                public void onAdFailedToLoad(LoadAdError e) {
                    failed(activity, s, e);
                }
            });
        }
    }

    private static void loaded(Slot s, Object ad) {
        s.loading = false;
        s.failures = 0;
        s.ad = ad;
        s.loadedAt = SystemClock.elapsedRealtime();
        Log.i(TAG, "ad " + s.kind + " is ready");
    }

    private static void failed(Activity activity, Slot s, LoadAdError e) {
        s.loading = false;
        long wait = RETRY[Math.min(s.failures++, RETRY.length - 1)];
        Log.w(TAG, "ad " + s.kind + ": " + e.getMessage() + "; again in " + wait / 1000 + " s");
        ui.postDelayed(() -> load(activity, s), wait);
    }

    private static boolean fresh(Slot s) {
        return s.loadedAt != 0 && SystemClock.elapsedRealtime() - s.loadedAt < FRESH;
    }

    public static boolean isReady(Activity activity, int kind) {
        Slot s = slots[kind];
        if (s.loadedAt != 0 && !fresh(s)) ui.post(() -> load(activity, s));
        return state == 2 && fresh(s) && !showing;
    }

    public static boolean show(Activity activity, int kind) {
        if (!isReady(activity, kind)) return false;
        Slot s = slots[kind];
        showing = true;
        s.result = null;
        ui.post(() -> {
            boolean[] earned = {false};
            FullScreenContentCallback end = new FullScreenContentCallback() {
                @Override
                public void onAdDismissedFullScreenContent() {
                    done(earned[0] ? "rewarded" : "closed");
                }

                @Override
                public void onAdFailedToShowFullScreenContent(AdError e) {
                    Log.w(TAG, "ad " + kind + " does not show: " + e.getMessage());
                    done("failed");
                }

                private void done(String result) {
                    s.drop();
                    s.result = result;
                    showing = false;
                    load(activity, s);
                }
            };
            if (s.ad instanceof RewardedAd) {
                RewardedAd ad = (RewardedAd) s.ad;
                ad.setFullScreenContentCallback(end);
                ad.show(activity, item -> earned[0] = true);
            } else if (s.ad instanceof InterstitialAd) {
                InterstitialAd ad = (InterstitialAd) s.ad;
                ad.setFullScreenContentCallback(end);
                ad.show(activity);
            } else {
                s.result = "failed";
                showing = false;
            }
        });
        return true;
    }

    public static boolean isShowing() {
        return showing;
    }

    /** How the last ad of this sort ended; said once. */
    public static String takeResult(int kind) {
        String r = slots[kind].result;
        if (r == null) return "";
        slots[kind].result = null;
        return r;
    }

    public static void showBanner(Activity activity, String unit, boolean top) {
        ui.post(() -> {
            bannerWanted = unit;
            bannerTop = top;
            if (state == 2) makeBanner(activity);
        });
    }

    @SuppressWarnings("deprecation") // its successor only has the large banners, too much for a game
    private static void makeBanner(Activity activity) {
        removeBanner();
        float density = activity.getResources().getDisplayMetrics().density;
        ViewGroup root = activity.findViewById(android.R.id.content);
        AdView view = new AdView(activity);
        view.setAdUnitId(bannerWanted);
        // half of a screen on its side is enough, and leaves the thumbs free
        int width = (int) (root.getWidth() / density);
        if (root.getWidth() > root.getHeight()) width = Math.max(320, width / 2);
        view.setAdSize(AdSize.getCurrentOrientationAnchoredAdaptiveBannerAdSize(activity, width));
        view.setAdListener(new AdListener() {
            @Override
            public void onAdLoaded() {
                if (view == banner) bannerHeight = view.getAdSize().getHeightInPixels(activity);
            }

            @Override
            public void onAdFailedToLoad(LoadAdError e) {
                Log.w(TAG, "banner: " + e.getMessage());
            }
        });
        FrameLayout.LayoutParams at = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        at.gravity = (bannerTop ? Gravity.TOP : Gravity.BOTTOM) | Gravity.CENTER_HORIZONTAL;
        banner = view;
        activity.addContentView(view, at);
        view.loadAd(new AdRequest.Builder().build());
    }

    private static void removeBanner() {
        bannerHeight = 0;
        if (banner == null) return;
        ((ViewGroup) banner.getParent()).removeView(banner);
        banner.destroy();
        banner = null;
    }

    public static void hideBanner() {
        ui.post(() -> {
            bannerWanted = null;
            removeBanner();
        });
    }

    public static int bannerHeight() {
        return bannerHeight;
    }

    public static boolean hasPrivacyChoices() {
        return privacy;
    }

    public static void showPrivacyChoices(Activity activity) {
        ui.post(() -> UserMessagingPlatform.showPrivacyOptionsForm(activity, e -> {
            if (e != null) Log.w(TAG, "privacy choices: " + e.getMessage());
            consented(activity, UserMessagingPlatform.getConsentInformation(activity));
        }));
    }
}
