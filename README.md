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
GARTEN_CAPTURE=target GARTEN_SEED=17 GARTEN_TILT=-7 GARTEN_FRAMES=168 GARTEN_FOLLOW=94 \
  cargo +stable test --locked --release --target aarch64-apple-darwin --lib gpu::tests -- --ignored
ffmpeg -f rawvideo -pixel_format rgba -video_size 1280x800 -framerate 60 -i target/game.rgba \
  -c:v libx264 -pix_fmt yuv420p -movflags +faststart target/fuchs.mp4
```

Die Kamera geht ab Bild 94 vorwärts. Mit `GARTEN_SIDE` lässt sich der erste Wegweiser für ein Standbild um die angegebene Gradzahl drehen. `GARTEN_BLOOM` gibt den Abstand zwischen Gartenverwandlungen in Sekunden vor. Für die komplette Fahrt zur Glocke ersetze die Angaben zu Startwert, Blickwinkel und Verfolgung durch `GARTEN_TOUR=1 GARTEN_FRAMES=351`. Ohne `GARTEN_FOLLOW` bleibt sie stehen. Die Rohdatei belegt rund 656 MiB bei 168 Bildern. Der Test begrenzt die Aufnahme auf 600 Bilder. Weitere Startwerte für `GARTEN_SEED` sind 7 für den Hasen, 6 für das Rotkehlchen, 25 für den Frosch, 0 für das Eichhörnchen und 19 für den Hirsch.

Der Metal-Test rendert den größten Garten nach einer Aufwärmphase mit Bewegung, Drehung und Wandel in eine Textur. Er wartet jeweils auf die GPU. Die Messung schließt die tatsächliche Bildschirmausgabe aus. Beide Tablet-Profile werden dabei nur mit Metal auf ihre Renderkonfiguration geprüft.

## ProMotion und variable Bildwiederholrate auf dem Mac

Wähle unter **Systemeinstellungen → Displays → Wiederholrate** auf einem passenden MacBook Pro **ProMotion**. Bei einem externen [Adaptive-Sync-Display](https://support.apple.com/de-de/102144) wählst du den variablen Bereich und wechselst mit F11 ins [Vollbild](https://developer.apple.com/videos/play/wwdc2021/10147/?time=351). Im Fenster bestimmt macOS, wann die gemeinsam dargestellten Inhalte auf den Bildschirm gelangen.

Ab macOS 14 gibt ein [CADisplayLink am Spielfenster](src/platform/mac.rs) den Bildtakt vor. Er folgt dem Fenster auf einen anderen Monitor. Das Spiel fragt 60 bis höchstens 120 Bilder/s an und bevorzugt die höchste unterstützte Rate in diesem Bereich. Bei langsameren Displays begrenzt es die Anfrage auf deren Maximum. Metal synchronisiert die Ausgabe über FIFO. Auf älteren Systemen oder bei ausbleibenden Rückrufen übernimmt ein Zeitgeber. Bei Fokusverlust oder einem verdeckten Fenster pausiert das Spiel. Displaymodus, Energiesparmodus und Temperatur können die [tatsächliche Bildrate begrenzen](https://developer.apple.com/documentation/quartzcore/cadisplaylink/preferredframeraterange).

Die Simulation läuft in festen Schritten von 1/60 Sekunde. Für höhere Bildraten berechnet das Spiel [Zwischenbilder](src/session/blend.rs) für Kamera, Gang der Tiere, Licht und zeitabhängige Effekte. Die Pfoten folgen dabei der tatsächlich zurückgelegten Strecke. Bei einem neuen Wegenetz gilt sofort der aktuelle Zustand der Hecken. Spielstände enthalten ausschließlich den Simulationszustand.

### Sichtbare Bilder messen

Baue die App wie in [PACKAGING.md](PACKAGING.md) beschrieben. Lass den Test ohne Eingaben im Vordergrund laufen.

```sh
log=$(mktemp "$PWD/target/garten-display.XXXXXXXX")
open -W -n --env GARTEN_DISPLAY_BENCH=12 --stderr "$log" "$PWD/target/dist/Gartenlabyrinth.app"
cat "$log"
dir=$(sed -n 's/^Bildschirmtest in //p' "$log")
plutil -p "$dir/performance.json"
```

`GARTEN_DISPLAY_BENCH` akzeptiert 4 bis 60 ganze Sekunden. Die stumme Testfahrt startet im größten Garten mit Startwert 10889, folgt dem Fuchs am Wasser, läutet die Glocke und dreht die Kamera. Alle 4,4 Sekunden Spielzeit wandeln sich die Wege. Glocke und Wandel lösen die reguläre Speicherung aus. Für Vollbild ergänze vor `--stderr` die Option `--env GARTEN_BENCH_FULLSCREEN=1`. Der Test legt ein eigenes temporäres Verzeichnis an und beendet die App automatisch. Für einen Vergleich ohne Raytracing ergänze vor `--stderr` die Option `--env GARTEN_NO_RT=1`. In den GPU-Tests verlangt `GARTEN_REQUIRE_RT=1` die erfolgreiche Einrichtung der Raytracing-Pipeline im Mac-Profil.

Im normalen Spiel schreibt die App [den Bericht](src/metrics.rs) beim Pausieren und Beenden als `performance.json` in den Spielstandordner. Die oberste Ebene (`cpu_present`) misst Aufrufe der Bildausgabe auf der CPU. Die erste Bildausgabe und Eingabe sind getrennte Zeitpunkte. Die CPU-Statistik für `play` und `surge` beginnt nach 60 Aufwärmbildern.

Auf dem Mac erfasst `visible` die letzten 7.200 Spielbilder einschließlich der Aufwärmphase. Metal meldet über [MTLDrawable.presentedTime](https://developer.apple.com/documentation/metal/mtldrawable/presentedtime) den Zeitpunkt der Anzeige. Prüfe für einen belastbaren Lauf, ob das Spiel im Vordergrund blieb und tatsächlich Bilder angezeigt wurden.

| Feld unter `visible` | Bedeutung |
| --- | --- |
| `display_max_hz`, `variable_refresh_supported`, `fullscreen` | Zuletzt gemeldetes Displaymaximum, Unterstützung für variable Bildwiederholraten und Vollbildstatus |
| `shown`, `focused_frames`, `display_link_frames` | Angezeigte Bilder und wie viele davon mit Fensterfokus bzw. durch den DisplayLink entstanden |
| `dropped`, `pending` | Übersprungene Bilder und bei Berichtserstellung noch ausstehende Rückmeldungen |
| `all`, `play`, `surge` | Alle ununterbrochenen Spielintervalle sowie getrennte Werte für Erkundung und Wandel |
| `surge_transitions`, `display_changes` | Bildabstände an den Grenzen des Wandels und beim Wechsel von Vollbild, maximaler Rate oder variabler Bildwiederholung |
| `repeated_animation_times` | Aufeinanderfolgende Bilder mit demselben Animationszeitpunkt |
| `first_32_over_33_ms` | Die ersten 32 Abstände über 33 ms mit Spielzeit und Phase |

Für kurze Ruckler sind `all.p95_ms`, `all.p99_ms` und `all.max_ms` aufschlussreich. Bei 60 Bildern/s stehen pro Bild rund 16,67 ms zur Verfügung, bei 120 rund 8,33 ms. `all.min_frames_in_1s` zählt die Bilder in der langsamsten gleitenden Sekunde. Prüfe den Wechsel zwischen 60-Hz-Display und ProMotion sowie F11 in einem eigenen Lauf.

### Gemessene Bildausgabe auf dem M4 Pro

Je 15 Sekunden im Vordergrund auf dem eingebauten ProMotion-Display mit 120 Hz, im größten Garten mit aktiver Lastregelung. Die Pixelwerte beziehen sich auf die Ausgabe. Die interne 3D-Auflösung kann während der Fahrt sinken.

| Modus | Angezeigte Bilder | Ø Bilder/s | Langsamste Sekunde | P95 | P99 | Längster Abstand |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fenster 2560 × 1600 | 1759 | 118,1 | 96 | 8,33 ms | 16,67 ms | 16,67 ms |
| Vollbild 3456 × 2168 | 1695 | 113,6 | 86 | 16,67 ms | 16,67 ms | 33,33 ms |

Im Vollbild gab es einen einzelnen Abstand über 33 ms bei Spielzeit 0,037 s, unmittelbar beim Start. Während des Wandels lag der längste Abstand dort bei 16,67 ms. Metal meldete je drei verworfene Bilder. Im Fenster standen beim Ende noch drei Rückmeldungen aus. Der Lauf enthielt im Fenster vier und im Vollbild drei wiederholte Animationszeitpunkte. Die Werte beziehen sich auf diese beiden Fahrten. Ein physischer Monitorwechsel und die Bildausgabe der Tablets wurden nicht gemessen.

Unter Android liefert die Fensterbibliothek keine Bildwiederholfrequenz. Für die Abnahme sind der tatsächliche Displaymodus, die angezeigten Bilder und die Touch-Bedienung vor Ort zu prüfen. Die Ziele sind 30 Bilder/s auf dem Fire KFTRWI und 45 Bilder/s auf dem Redmi Pad SE.

## Tiere, Garten und Licht

Die [Bewegungen der Tiere](src/scene/gait.rs) richten sich nach der zurückgelegten Strecke. Beim Trab setzen Fuchs und Hirsch diagonal gegenüberliegende Pfoten oder Hufe auf. Beim Wenden heben sie die Füße nacheinander an. Hase, Frosch und Eichhörnchen gehen vor dem Absprung in die Hocke und federn die Landung ab. Das Rotkehlchen breitet die Flügel aus und faltet sie nach der Landung wieder ein. Wenn du auf dem nächsten Wegstück stehst, wartet das Tier. Säge, Kanister, Glocke und Wandelpilze stehen seitlich am Weg.

Beim Fuchs greifen die unterschiedlichen Profile von Vorderlauf, Sprunggelenk und Pfote ineinander. Die Zehen rollen in der Luft ab. Beim ersten Blick zum Spieler steht der Fuchs schräg mit allen vier Pfoten auf dem Weg. Auf einen nahen Glockenschlag legt er die Ohren zurück und schnuppert. Das Fell wächst aus den Oberflächen der animierten Modelle. Die feinen Spitzen legen sich mit zunehmender Entfernung an.

[Blütendrachen, lebendige Bäume und Blüteninseln](src/scene/enchantment.rs) reagieren auf Nähe, Glockenschlag und Gartenwandel. An der Glocke landet der Drache auf einer Knospe und dreht sich in Richtung des Tores. Bei der Verwandlung markiert eine goldene Welle die geänderten Hecken. Blätter wirbeln neben den Durchgängen. Der neue Weg ist sofort begehbar.

Zwischen den Blüten fliegen [Schmetterlinge](src/scene/butterflies.rs). Wind bewegt die Gräser und trägt Blütenblätter über den Weg. An den Eingängen hängen goldene Sterne zwischen den Blütentrauben. Am Wegrand stehen kleine Feenhäuser mit leuchtenden Fenstern.

Im Vordergrund bestehen Rosen, Hortensien und Lorbeer aus einzelnen gewölbten Blättern. Beim Laden berechnet der Renderer aus 18 Richtungen die Abschattung der Modelle. Die Gelenke der Tiere bewegen die so schattierten Oberflächen mit. Die Sonne wirft zusätzliche Schatten, die auch die Lücken im Laub berücksichtigen. Von Pilzen, Laternen, Sternen und Feenhäusern beleuchten jeweils die sechs nächstgelegenen Lichtquellen ihre Umgebung.

Für dichtes Fülllaub, Farne, Baumkronen und weiter entfernte Blüten nutzt der Renderer [Pflanzentexturen](assets/textures/QUELLEN.txt) auf gebogenen Flächen. In [scene.json](assets/scene.json) legt `relief_range` die Reichweite der detaillierten Blütenmodelle für Mac, Fire und Redmi in Feldern fest. Die Reihenfolge der Pflanzen bleibt über die Grafikprofile hinweg erhalten.

Der [Bach](src/scene/brook.rs) folgt einzelnen Heckenseiten. Sein Oberflächengitter verläuft in Bögen zwischen modellierten Steinen. Am Eingang gibt es eine flache Furt. Schritte erzeugen auslaufende Wellen. Auf geeigneten Macs verwendet die [Wasserspiegelung](src/gpu/reflection.rs) Metal-Strahlenabfragen für sichtbare Wasserflächen. Die Ufergeometrie bleibt gespeichert, für nahe Tiere wird eine vereinfachte Form mit derselben Pose aktualisiert. Der Shader blendet die Spiegelung in der Ferne aus. Ohne Unterstützung oder bei Fehlern im optionalen Shader kommen Farben von Himmel, Laub und Lampen zum Einsatz.

### Detailstufen und Last

Die [vier Detailstufen](src/scene/detail.rs) orientieren sich an der projizierten Größe von Tieren, Drachen, Blüten, Hecken und Baumkronen. Getrennte Schaltschwellen beim Näherkommen und Entfernen vermeiden häufige Wechsel. Die Bezugsgröße ist unabhängig von der momentanen internen Auflösung. Bewegliche Tiermodelle behalten ihre eigene Kennung, Pflanzen ihre feste Position. Für die Wasseroberfläche gehen Nahwellen, Reflexion, Umgebungsfarben und Himmelslicht mit der Entfernung ineinander über.

Die [Lastregelung](src/gpu/budget.rs) wertet Bildabstände und optional asynchron ausgelesene GPU-Zeitstempel aus. Unter Last sinkt zuerst die Dichte ferner Details. Die Nähe von Tieren, die Furt und der Gartenwandel beeinflussen dabei das Laub. Der Lichtstreifen und die Blüten an geänderten Wegen bleiben erhalten, die Zahl der schwebenden Sporen kann sinken. Bei anhaltender Last wechselt die 3D-Auflösung stufenweise bis hinunter auf 60 Prozent der Profilauflösung. Freie Reserven führen nach mindestens 1,45 Sekunden zur nächsten höheren Stufe. Die Oberfläche bleibt in voller Auflösung.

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

Die maßgebliche Version steht im Workspace in [Cargo.toml](Cargo.toml). Beide Zielplattformen lösen wgpu 31.0.1 auf. Nach Aufnahme der macOS-Bindings ergab `cargo +stable update --dry-run` keine weiteren kompatiblen Aktualisierungen. `cargo +stable tree --locked --duplicates --target aarch64-apple-darwin` und derselbe Befehl für `aarch64-linux-android` zeigen die parallel benötigten Versionsreihen.

| Plattform | Ältere weiterhin aufgelöste Versionen |
| --- | --- |
| Beide | miniz_oxide 0.8.9, syn 2.0.119 |
| macOS | bitflags 1.3.2, block2 0.5.1, objc2 0.5.3, objc2-app-kit 0.2.2, objc2-foundation 0.2.2 |
| Android | hashbrown 0.16.1, jni-sys 0.3.1, thiserror und thiserror-impl 1.0.69 |

## Lizenzen

Für den eigenen Code gilt [AGPL-3.0-or-later](LICENSE). Die [Hinweise zu den Rust-Paketen](assets/legal/THIRD_PARTY.txt) sind in beiden Paketen enthalten. Abschnitt 3 nennt die 26 Pakete, deren lokale Archive keine eigene Lizenzdatei enthalten. Für diese wurden die Lizenzangaben aus den Paketmetadaten und die zugehörigen Standardtexte übernommen. Die vollständigen ursprünglichen Urhebervermerke sind dort nicht für jedes Paket belegt. [Quellen und Schriftlizenzen](assets/ui/QUELLEN.txt) liegen beim Titelbild.
