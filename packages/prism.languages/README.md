# Languages

A game in several languages. One text file per language in `assets/lang/`, named by its code:

```text
# assets/lang/pt-BR.lang
language = Português
source = yes                       # the one you write first: what another language lacks comes from it

menu.play = Jogar
fish.zero = Nada hoje.
fish.one = {who} pegou {n} peixe
fish.other = {who} pegou {n} peixes
letter = Querida Ana,\nhoje choveu.
```

**In the interface** a text that starts with `@` is a key. Write `@menu.play` as the text of a button in the UI document. It is
shown in the player's language, and changes while it is on the screen when the language does. With values:
`@fish(n={caught}, who={name})`, where `{caught}` and `{name}` are the bindings of the document.

**In a script**

```gobo
use lang
use ui

fn caught(label: Entity, n: int) {
    ui::set_text(label, "@fish(n={n}, who=Ana)")          // best: it follows the language by itself
    log::info(lang::t("menu.play"))                        // the text now
}

fn on_language_button() { lang::next() }          // goes through the languages
```

| Function | What it gives |
|---|---|
| `t(key)` | the text, with the values in brackets |
| `has(key)` | is there one? |
| `all()`, `name_of(code)` | the languages, and what each calls itself, for a menu |
| `current()`, `set(code)`, `next()` | the one that speaks; the choice is remembered (the preference `prefs.language`) |

**Which language at the first start:** the one of the computer or phone, or one of its family (`pt-PT` gets `pt-BR`); else the source.

**Plurals:** the value `n` chooses among `.zero`, `.one`, `.two`, `.few`, `.many` and `.other`, by the rules of the language.
`.zero` is used for 0 in every language when it is written. English, Portuguese, Spanish, French, Italian, German, Dutch, Polish, Russian,
Ukrainian, Czech, Slovak, Serbian, Croatian, Arabic, Chinese, Japanese, Korean, Indonesian, Vietnamese and Thai have theirs; any other counts as English does.

**While you make the game** a debug build reads a file again when you save it, and says in the Console which texts a language lacks and which keys nobody has.

**Your font must have the letters.** The font a game has when it names none is made for English: `ç`, `ã` and `é` come out as boxes. Put a font
with them in `assets/fonts/` and name it as the token `font` of the style sheet, `tokens: { "font": "fonts/FiraSans-Regular.ttf" }`: then it is
the font of every text, also of what packages write. New projects come with one.

**Limits:** text is laid out from left to right. The Studio's editor shows the key, the
running game shows the text.
