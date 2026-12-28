<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Gartenmodelle

Die Bibliothek liest `models/index.json` über dieselbe Paketfunktion wie die Spielwelt. Alle Modelle verwenden Meter, ein rechtshändiges Koordinatensystem und eine nach oben weisende Y-Achse. Figuren schauen in Richtung −Z. Auf dem Boden stehende Objekte haben ihren Ursprung am Fuß. `spore` dient als Partikel und hat seinen Ursprung im Mittelpunkt.

## Modell bearbeiten

Die Dateien in `assets/models/` lassen sich ohne Neukompilierung ändern. Zum Ausprobieren in einer Kopie des Asset-Pakets die Farbe `fur` in `index.json` oder die Ohrstellung in `animals.json` ändern und das Paket erneut laden.

- `index.json` bestimmt die Version des Formats, die Einheit, den Startwert für die Streuung sowie Farben, Querschnitte und die Liste der Szenendateien.
- `garden.json` enthält die Hecken, den Durchgang, die Blumen und kleine Objekte am Weg.
- `animals.json` beschreibt die sechs Tiere einschließlich ihrer Gelenke.
- `dragon.json`, `heartwood.json` und `bower.json` enthalten die Blütendrachen, die beweglichen Baumgesichter und die schwebenden Gärten.
- `butterflies.json` enthält die Schmetterlinge `morpho` und `emberwing` mit beweglichen Flügeln.
- `cottages.json` enthält die Feenhäuser mit Sternspitze und Glockenturm.
- `starlight.json` beschreibt die Sternanhänger, den Blauregen, die Gräser und die einzelnen Blütenblätter im Wind.
- `tools.json` enthält die Fundstücke, die Glocke und das verschlossene Tor.
- `landmarks.json` definiert die Bäume, die Wassermühle, den Brunnen und die Eule auf ihrem Sockel.
- `paradise.json` enthält den Rosenbogen, die Laterne, die Riesen- und Honigpilze, die Uferpflanzen und die bemoosten Steine. Die Blütenköpfe `briar` und `lacecap` zeigen entlang der lokalen positiven Z-Achse aus der Hecke heraus.

Eine Szene enthält wiederverwendbare Gruppen in `parts` und die öffentlich auswählbaren Modelle in `models`. Beide sind Listen von Knoten pro Kennung. Jeder Knoten referenziert mit `use` ein Profil oder eine Gruppe. Gruppen können Teile aus allen Szenendateien verwenden. Die Listenreihenfolge bestimmt auch die Reihenfolge der Zufallswerte eines Modells.

## Geometrie und Farbe

Ein Profil besteht aus `sides` Segmenten pro Ring und einer Folge `rings`. Die fünf Werte jedes Rings sind die Höhe, die Halbachsen in X und Z und die Verschiebung der Ringmitte in X und Z. Die erste und letzte Zeile sind Spitzen mit beiden Radien null. Die inneren Ringe haben positive Radien. Mit `open` entsteht eine halbe Schale. Das erlaubt gefaltete Blätter mit zwei Segmenten und einer Mittelrippe. Das Material der offenen Flächen muss beidseitig sichtbar sein.

`paint` wählt einen sRGB-Farbverlauf. Die sechsstelligen Hexwerte wandern von der ersten Spitze bis zur letzten, gleichmäßig über die Ringnummern verteilt. Die Farbe einer Gruppe gilt für alle Teile ohne eigene Farbangabe. `glow` am Profil steuert die Selbstleuchtkraft zwischen null und eins.

## Tieroberflächen und Entfernung

`surface` legt die Oberfläche einer Gruppe oder eines Profils fest. Ein Kind kann das Material wechseln, etwa von `fur` am Kopf zu `eye` und `iris` am Auge. Die Koordinaten für Fellstrich und Federzeichnung werden in der Ruhepose berechnet und bewegen sich mit dem Gelenk.

Mit `groom` an einem Profil lassen sich einzelne Deckhaare hinzufügen. `count` begrenzt ihre Anzahl auf höchstens 4096 pro Profil. `length` und `width` sind Länge und Ansatzbreite in Metern nach der Skalierung. Die lokale Kämmrichtung `direction` wird auf die Oberfläche projiziert. Beim Material `tail` folgt sie zusätzlich dem Bogen der Ringmitten.

Ein Modell mit `surface` am Wurzelknoten erhält vier Geometriestufen von 0 für die Nähe bis 3 für die Ferne. Die Bibliothek reduziert Ringzahl, Segmente und Haardichte. `through` gibt am Profil die letzte sichtbare Stufe an. Für eine bestimmte Stufe liefern `Library::mesh_at` und `Library::pose_at` zusammenpassende Indizes und bewegte Vertices. `Library::mesh` und `Library::pose` verwenden Stufe 0.

## Transformation und Bewegung

`size`, `turn` und `at` sind dreidimensionale Vektoren in der Reihenfolge X, Y, Z. Der Knoten skaliert zuerst, dreht dann lokal mit Eulerwinkeln in Grad und verschiebt zuletzt. Die Drehmatrix ist Y × X × Z.

`repeat.count` bestimmt die Anzahl der Kopien. `step` verschiebt die Kopien in gleichmäßigen Abständen. `spin` dreht sie mit ihrer gesamten Verschiebung um den Ursprung der übergeordneten Gruppe. `spread` und `tilt` erlauben Abweichungen pro Achse in Metern und Grad. `vary` und `shade` bestimmen die maximale relative Abweichung von Größe und Helligkeit.

Eine `motion` bewegt den Knoten samt allen Kindern um seinen lokalen Ursprung. `period` ist die Dauer in Sekunden. `phase` verschiebt den Start um einen Anteil des Zyklus. `wave` bestimmt den maximalen Ausschlag der sinusförmigen Drehung in Grad und `spin` die gleichförmige Drehung pro Zyklus. Für eine nahtlose Dauerdrehung ganze Umdrehungen angeben.

Der Test `cargo +stable test --offline -p topiary` prüft unter anderem die geladenen Modelle, Dreiecksbudgets, Animationen und ungültige Verweise. Mit `-- --nocapture` gibt er auch Größen und Dreieckszahlen aus.

Mit `bone` erhält ein Teil einen Namen für die individuelle Bewegung einer Figur. `Library::pose` liefert die bewegten Vertices bei unveränderter Indexfolge. Die übergebene Funktion erhält den Namen, den Gelenkpunkt in Modellkoordinaten und den Ausschnitt des Vertexpuffers. Sie läuft nach der eigenen `motion` und vor den Bewegungen der Eltern. So kann etwa das Auge blinzeln und anschließend der Kopf das ganze Auge drehen. `Library::mesh` führt nur die zeitgesteuerten Bewegungen aus.
