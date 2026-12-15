# Dark UI kit

The look of Volley's menus, made general: a **style sheet** and four **widget prefabs** that use
its classes.

* `ui/dark.style.ron`: tokens (`$bg`, `$panel`, `$accent`, `$accent_2`, sizes) and classes
  (`title`, `heading`, `label`, `small`, `button`, `wide`, `card`, `veil`, `hud-start`, `hud-end`).
  Give it to the UI plugin: `.style("packages/prism_ui_kit_dark/ui/dark.style.ron")`. Installing copies the
  files into your project (`assets/packages/prism_ui_kit_dark/`), so change a token there and every widget follows.
* `ui/widgets/*.ui.ron`: `button`, `card`, `dialog`, `stat`. They show in the UI editor's palette
  as the project's UI prefabs and drop into any UI document.

The classes are the ones Volley uses, so a project that already speaks them switches by changing
the one path.
