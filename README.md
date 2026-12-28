<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Gartenlabyrinth

Ein 3D-Heckenlabyrinth für Apple-Silicon-Macs und Android-Tablets. Folge den Tieren, suche den Schlüssel und schließe das Gartentor auf. Die vier Größen unterscheiden sich in Wegenetz, Begegnungen und Ausdehnung. Die Spielzeiten im Menü sind Schätzungen. Du kannst dir beliebig viel Zeit lassen.

## Spielen

Die gebaute Mac-App öffnest du mit `open target/dist/Gartenlabyrinth.app`. Das gemeinsame Android-Paket heißt `target/dist/Gartenlabyrinth.apk`. Beide sind für lokale Tests signiert. Wie du die Pakete selbst baust, steht in [PACKAGING.md](PACKAGING.md).

| Aktion | Mac | Tablet im Querformat |
| --- | --- | --- |
| Gehen | W, A, S, D | Stick links unten |
| Umsehen | Maus, Trackpad oder Pfeiltasten | Auf der freien Fläche wischen |
| Aufnehmen, läuten, sägen oder öffnen | E oder linke Maustaste | Aktion oder eingeblendeten Hinweis antippen |
| Pause | Esc | II oben rechts |
| Vollbild | F11 oder Menü | Automatisch |

Eine Glocke zeigt für kurze Zeit mit einem goldenen Punkt die Richtung zum Ausgang. Am verschlossenen Tor erhältst du einen Hinweis auf das Versteck, den du in der Pause nachlesen kannst. Wenn du zuerst den Schlüssel findest, kannst du ihn gleich mitnehmen.

Pilze verändern Wege, Blüten und Licht. Auch der Garten selbst löst Verwandlungen aus. Vertraute Tiere, Bauwerke und das Versteck bleiben erhalten. Junge Triebe zwischen zwei Stämmen zeigen, wo die Kettensäge ansetzt. Sie hat Benzin für einen Schnitt. Der Reservekanister reicht für einen weiteren. Die Öffnungen bleiben erhalten und ihre Anschlusswege wechseln. Der Garten ist auch ohne Säge lösbar.

Die kleinen goldenen Honigpilze am Bach beleuchten den Wegrand. Die großen violett-roten Pilzgruppen mit schwebenden Sporen lösen beim Benutzen den Wandel aus. Der flache Bach ist begehbar.

## Spielstände

Jeder neue Garten hat eine eigene Datei. Das Spiel speichert beim Anlegen, bei wichtigen Ereignissen, alle 15 Sekunden Spielzeit und beim Pausieren. Unter **Meine Gärten** stehen die jüngsten Besuche oben. Das Kreuz öffnet eine Rückfrage zum Entfernen genau dieses Gartens.

- Auf dem Mac liegen die Daten in `~/Library/Application Support/Gartenlabyrinth/`. Für isolierte Tests lässt sich der Pfad über `GARTEN_SAVES` ändern.
- Auf Android liegen die Daten im privaten Verzeichnis der App. Die Deinstallation löscht sie.
- Der synchron ausgeführte Schreibvorgang ersetzt die bisherige Datei erst nach erfolgreichem Schreiben und Synchronisieren. Dadurch bleibt beim Löschen kein asynchroner Speichervorgang in der Warteschlange.

## Entwickeln und prüfen

```sh
cargo +stable run --locked
cargo +stable test --locked --workspace --lib --bins
cargo +stable clippy --locked --workspace --all-targets -- -D warnings
cargo +stable fmt --all -- --check
```

Der zweite Befehl ist der schnelle Unit-Test-Lauf. Er funktioniert ohne Grafikgerät, Soundausgabe oder angeschlossenes Tablet. [Der Durchlauftest](src/session/replay.rs) bewegt die Spielfigur bei 30, 45 und 60 simulierten Bildern pro Sekunde mit den regulären Aktionen. Er prüft Hecken, Glocke, Pilz, Schlüssel, Laden, Entriegeln und das erneute Öffnen eines gewonnenen Gartens.

Ergänzende Prüfungen auf dem Mac mit eingerichtetem Android-SDK und JDK laufen mit folgenden Befehlen.

```sh
cargo +stable test --locked --workspace -- --include-ignored
GARTEN_CAPTURE=target GARTEN_SEED=7 cargo +stable test --locked --lib gpu::tests -- --ignored
cargo +stable test --locked --release --target aarch64-apple-darwin --lib benchmark_moving -- --ignored --nocapture
```

Die Bildprüfung schreibt `target/menu.png` und `target/game.png`. Mit `GARTEN_SEED=1` siehst du den Fuchs am Bach, mit `GARTEN_SEED=87 GARTEN_TILT=6` die Lamellen im Pilzgarten. Vor der Aufnahme wartet der Test optional `GARTEN_WAIT` Schritte, geht `GARTEN_STEPS` Schritte vorwärts und dreht den Blick mit `GARTEN_TURN` und `GARTEN_TILT` um die angegebenen Winkel in Grad. Ein Schritt dauert 1/60 Sekunde.

Für eine kurze Aufnahme vom Anlaufen des Fuchses kannst du die Bildfolge mit FFmpeg in ein Video umwandeln.

```sh
GARTEN_CAPTURE=target GARTEN_SEED=2 GARTEN_TILT=-4 GARTEN_FRAMES=168 GARTEN_FOLLOW=94 \
  cargo +stable test --locked --release --target aarch64-apple-darwin --lib gpu::tests -- --ignored
ffmpeg -f rawvideo -pixel_format rgba -video_size 1280x800 -framerate 60 -i target/game.rgba \
  -c:v libx264 -pix_fmt yuv420p -movflags +faststart target/fuchs.mp4
```

Die Kamera geht ab Bild 94 vorwärts. Ohne `GARTEN_FOLLOW` bleibt sie stehen. Die Rohdatei belegt rund 656 MiB bei 168 Bildern. Der Test begrenzt die Aufnahme auf 600 Bilder. Weitere Startwerte für `GARTEN_SEED` sind 7 für den Hasen, 6 für das Rotkehlchen, 25 für den Frosch, 0 für das Eichhörnchen und 19 für den Hirsch.

Der Metal-Test rendert den größten Garten nach einer Aufwärmphase mit Bewegung, Drehung und Wandel in eine Textur. Er wartet jeweils auf die GPU. Die Messung schließt die tatsächliche Bildschirmausgabe aus. Beide Tablet-Profile werden dabei nur mit Metal auf ihre Renderkonfiguration geprüft.

## Tiere, Garten und Licht

Die [Bewegungen der Tiere](src/scene/gait.rs) richten sich nach der zurückgelegten Strecke. Beim Trab setzen Fuchs und Hirsch diagonal gegenüberliegende Pfoten oder Hufe auf. Beim Wenden heben sie die Füße nacheinander an. Hase, Frosch und Eichhörnchen gehen vor dem Absprung in die Hocke und federn die Landung ab. Das Rotkehlchen breitet die Flügel aus und faltet sie nach der Landung wieder ein. Wenn du auf dem nächsten Wegstück stehst, wartet das Tier. Säge, Kanister, Glocke und Wandelpilze stehen seitlich am Weg.

Zwischen den Blüten fliegen [Schmetterlinge](src/scene/butterflies.rs). Wind bewegt die Gräser und trägt Blütenblätter über den Weg. An den Eingängen hängen goldene Sterne zwischen den Blütentrauben. Am Wegrand stehen kleine Feenhäuser mit leuchtenden Fenstern.

Im Vordergrund bestehen Rosen, Hortensien und Lorbeer aus einzelnen gewölbten Blättern. Beim Laden berechnet der Renderer aus 18 Richtungen die Abschattung der Modelle. Die Gelenke der Tiere bewegen die so schattierten Oberflächen mit. Die Sonne wirft zusätzliche Schatten, die auch die Lücken im Laub berücksichtigen. Von Pilzen, Laternen, Sternen und Feenhäusern beleuchten jeweils die sechs nächstgelegenen Lichtquellen ihre Umgebung.

Für dichtes Fülllaub, Farne, Baumkronen und weiter entfernte Blüten nutzt der Renderer [Pflanzentexturen](assets/textures/QUELLEN.txt) auf gebogenen Flächen. In [scene.json](assets/scene.json) legt `relief_range` die Reichweite der detaillierten Blütenmodelle für Mac, Fire und Redmi in Feldern fest. Die Reihenfolge der Pflanzen bleibt über die Grafikprofile hinweg erhalten.

Der [Bach](src/scene/brook.rs) folgt einzelnen Heckenseiten. Sein Oberflächengitter verläuft in Bögen zwischen modellierten Steinen. Die Shader berechnen Wellen, Lichtmuster und eine angenäherte Spiegelung aus den Farben von Himmel und Laub.

Bei Pause und Programmende landet im Spielstandordner ein lokaler Bericht namens `performance.json`. Er enthält Zeiten bis zum ersten Bild und zur ersten Eingabe sowie Bildabstände nach 60 Aufwärmbildern. Die Daten beruhen auf den Aufrufen der Bildausgabe. Unter Android liefert die Fensterbibliothek keine Bildwiederholfrequenz. Für die Abnahme sind der tatsächliche Displaymodus, die angezeigten Bilder und die Touch-Bedienung vor Ort zu prüfen. Die Ziele sind 30 Bilder/s auf dem Fire KFTRWI und 45 Bilder/s auf dem Redmi Pad SE.

## Aufbau

| Pfad | Inhalt |
| --- | --- |
| [garden](garden/src/lib.rs) | Wege, Tiere, Kollision, Transformation, Inventar und Speicherformat |
| [topiary](topiary/README.md) | Datenformat für 3D-Modelle und Gelenkbewegungen |
| [src/session.rs](src/session.rs) | Eingabeaktionen und feste Simulationsschritte mit 60 Hz |
| [src/platform.rs](src/platform.rs) | Fenster, Lebenszyklus, Maus, Tastatur und Multitouch |
| [src/gpu.rs](src/gpu.rs) und [Shader](assets/shaders) | Eigenes Rendering mit wgpu, Metal und Vulkan |
| [world.json](assets/world.json), [scene.json](assets/scene.json), [layout.json](assets/ui/layout.json) | Erzeugung, Kamera, Licht, Grafikprofile und Steuerelemente |
| [xtask](xtask/src/main.rs) | Native Pakete, Versionsangaben und Signaturen |

Die maßgebliche Version steht im Workspace in [Cargo.toml](Cargo.toml). Beide Zielplattformen lösen wgpu 31.0.1 auf. Der letzte Abgleich mit dem Cargo-Register ergab keine Aktualisierung der Lockdatei. Einige transitive Pakete verbleiben wegen getrennter Versionsanforderungen in mehreren Reihen.

| Plattform | Ältere weiterhin aufgelöste Versionen |
| --- | --- |
| Beide | miniz_oxide 0.8.9, syn 2.0.119 |
| macOS | bitflags 1.3.2, block2 0.5.1, objc2 0.5.3, objc2-foundation 0.2.2 |
| Android | hashbrown 0.16.1, jni-sys 0.3.1, thiserror und thiserror-impl 1.0.69 |

## Lizenzen

Für den eigenen Code gilt [AGPL-3.0-or-later](LICENSE). Die [Hinweise zu den Rust-Paketen](assets/legal/THIRD_PARTY.txt) sind in beiden Paketen enthalten. Abschnitt 3 nennt die 25 Pakete, deren lokale Archive keine eigene Lizenzdatei enthalten. Für diese wurden die Lizenzangaben aus den Paketmetadaten und die zugehörigen Standardtexte übernommen. Die vollständigen ursprünglichen Urhebervermerke sind dort nicht für jedes Paket belegt. [Quellen und Schriftlizenzen](assets/ui/QUELLEN.txt) liegen beim Titelbild.
