The first version of Prism Studio that you can download: an editor for games made with [Bevy](https://bevyengine.org) and scripted in Gobo.

**This is a beta.** Keep your projects in git. File formats can still change between betas.

**You need** a Mac with Apple silicon, macOS 12 or newer, and Rust. [How to install it and make a first game](https://github.com/m4nd0r4s/prism-studio/blob/main/docs/install.md) takes you through it, with the step macOS asks for because the app is not signed by a paid developer account.

**What is in it**

* Scenes, prefabs and data, with undo, and a viewport that shows them as the game does.
* Play inside the editor; scripts and data change while the game runs.
* A code editor for Gobo with completion and a debugger.
* Five templates, and a Marketplace with more than fifty packages.
* Build and export for macOS, and for Android (tried on an emulator so far), with touch controls and ads as packages.

**Known limits**

* macOS on Apple silicon only. The export to the web is experimental. There is no export to the iPhone yet.
* The first build of a game downloads about 400 MB and takes several minutes.
* The Marketplace has the packages that came with the app; there is no online one yet.
