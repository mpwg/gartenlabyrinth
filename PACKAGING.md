<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Gartenlabyrinth lokal paketieren

Führe die Befehle auf einem Apple-Silicon-Mac im Projektstamm aus. Benötigt werden die Xcode Command Line Tools und ein aktuelles stabiles Rust mit Cargo. Das Rust-Werkzeug `xtask` nutzt die Systemprogramme für Bildgrößen, Signatur und Paketformate. Es hat keine eigenen Crate-Abhängigkeiten.

## macOS

```sh
rustup target add --toolchain stable aarch64-apple-darwin
cargo +stable run --locked -p xtask -- macos
open target/dist/Gartenlabyrinth.app
```

Die App enthält das ARM64-Programm, das App-Symbol, die Lizenz und den vollständigen Datenbaum in `Contents/Resources/assets/`. Der Build prüft die Property List und die lokale Ad-hoc-Signatur. Kopiere die App zur Startprüfung in ein Verzeichnis außerhalb des Projekts und öffne sie dort.

## Android

Setze `ANDROID_HOME` auf das installierte SDK mit `platforms/`, `build-tools/` und `ndk/`. Das Beispiel verwendet den üblichen Installationspfad. `xtask` wählt jeweils die höchste numerische Version und verwendet das JDK aus `JAVA_HOME` oder Homebrew unter `/opt/homebrew/opt/openjdk`. Die Pakettests liefen mit Android-Plattform 37.2, Build Tools 37.0.0, NDK r30 und OpenJDK 27.

```sh
export ANDROID_HOME="$HOME/Library/Android/sdk"
rustup target add --toolchain stable aarch64-linux-android
cargo +stable run --locked -p xtask -- android
```

`target/dist/Gartenlabyrinth.apk` enthält die ARM64-Bibliothek für Android 9 ab API 28 und Vulkan 1.0, die Startaktivität `android.app.NativeActivity` und die Spielinhalte. Der Android-AssetManager öffnet die Dateien relativ zur Wurzel von `assets/`. Die App-Kennung beider Pakete ist `org.gartenlabyrinth.game`.

Der Build prüft die APK-Signatur und die Ausrichtung der nativen Bibliothek auf 16 KiB. Er erzeugt beim ersten Lauf einen lokalen Testschlüssel in `target/gartenlabyrinth-debug.p12` und verwendet ihn bei weiteren Builds wieder. `cargo clean` entfernt den Schlüssel. Ein neu signiertes Paket lässt sich dann nicht als Update über eine bereits installierte Version mit dem alten Schlüssel installieren. Die Testsignaturen sind ausschließlich für lokale Builds vorgesehen.

## Version und Prüfung

Spiel und `xtask` erben die Version aus `[workspace.package]` in `Cargo.toml`. Für stabile Veröffentlichungen steigt der Android-`versionCode` durch die Formel `1 + MAJOR × 1_000_000 + MINOR × 1_000 + PATCH`. Die Obergrenzen sind 2099 für MAJOR und 999 für MINOR und PATCH. Zusätze für Vorabversionen und Build-Metadaten ändern die Zahl nicht.

```sh
cargo +stable test --locked -p xtask -- --include-ignored
cargo +stable run --locked -p xtask -- all
```

Die Pakettests bauen ein isoliertes kleines Testspiel. Sie starten dessen Mac-App, prüfen eingebundene Daten und Symbole und untersuchen das APK. Die beiden Android-Tests benötigen die oben genannte SDK-Umgebung. Prüfe anschließend das vollständige Spiel auf den Zielgeräten, einschließlich der Versionsanzeige im Spiel und der Bedienung per Touch.

## App-Symbol

Beide Pakete beziehen ihre Symbolgrößen aus [packaging/icon.png](packaging/icon.png). Das Motiv entstand mit dem integrierten Bildgenerator und dieser Eingabe.

> Use case: stylized-concept. A square, full-bleed launcher icon for an original 3D fairy-tale garden maze game. One friendly russet fox head with creamy white cheeks, perky ears, a small glossy black nose and bright curious eyes, facing the viewer and peeking out of dense dark emerald hedge leaves with a few glowing golden spores. Warm luminous sunlight, hand-crafted stylized 3D forms, crisp charming silhouette, simple contrasting shapes legible at tiny size. Center the face and both ears fully within a circular safe area, foliage all the way to square edges. No lettering, no typography, no borders, no rounded corners, no badges or watermark. 1024 x 1024.
