//! User-facing text. The code speaks English; other languages are tables from the English text to theirs.
//! What a table does not know stays English, so names and numbers simply pass through.
//!
//! To add a language, copy `DE`, translate it, and add it to `LANGUAGES` and to the choice in `pages.rs`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

type Table = &'static [(&'static str, &'static str)];

const LANGUAGES: [(&str, Table); 2] = [("en", &[]), ("de", DE)];

/// Index into `LANGUAGES`.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Speak this language, or with "auto" that of the TV's own menus. English is what everybody else gets.
pub fn choose(language: &str) {
    static TV: OnceLock<String> = OnceLock::new();
    let tv = TV.get_or_init(|| {
        std::fs::read_to_string("/var/luna/preferences/localeInfo")
            .ok()
            .and_then(|s| tv_language(&s))
            .unwrap_or_default()
    });
    let wanted = if language == "auto" { tv } else { language };
    let index = LANGUAGES.iter().position(|(id, _)| *id == wanted);
    ACTIVE.store(index.unwrap_or(0), Ordering::Relaxed);
}

fn tv_language(info: &str) -> Option<String> {
    let info = offpixel_json::parse(info).ok()?;
    let locale = info.path(&["localeInfo", "locales", "UI"])?.as_str()?;
    Some(locale.split('-').next()?.to_owned())
}

/// The language in use, as `en`.
pub fn code() -> &'static str {
    LANGUAGES[ACTIVE.load(Ordering::Relaxed)].0
}

pub fn tr(text: &str) -> &str {
    find(LANGUAGES[ACTIVE.load(Ordering::Relaxed)].1, text)
}

fn find(table: Table, text: &str) -> &str {
    match table.binary_search_by(|(en, _)| (*en).cmp(text)) {
        Ok(i) => table[i].1,
        Err(_) => text,
    }
}

/// Translate a sentence with gaps and fill each `{}` in turn.
pub fn fill(text: &str, parts: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = parts.iter();
    for (i, piece) in tr(text).split("{}").enumerate() {
        if i > 0 {
            out.push_str(parts.next().copied().unwrap_or_default());
        }
        out.push_str(piece);
    }
    out
}

/// Sorted by the English text.
#[rustfmt::skip]
const DE: Table = &[
    ("%weekday, %month %day", "%weekday, %day. %month"),
    ("(Hidden Network)", "(Verstecktes Netzwerk)"),
    ("-50 (warm) is the most accurate setting for movies.", "-50 (warm) ist die farbtreueste Einstellung für Filme."),
    (".", ","),
    ("0 to 10 is neutral. Higher values add artificial edges.", "0 bis 10 ist neutral. Höhere Werte erzeugen künstliche Kanten."),
    ("10 min", "10 Min."),
    ("15 min", "15 Min."),
    ("2 min", "2 Min."),
    ("30 min", "30 Min."),
    ("5 min", "5 Min."),
    ("50 is the reference value. Higher values make blacks gray, lower values hide shadow detail.", "50 ist der Referenzwert. Höhere Werte machen Schwarz grau, niedrigere verdecken Details in Schatten."),
    ("60 min", "60 Min."),
    ("AI Brightness", "AI-Helligkeit"),
    ("AI Picture", "AI-Bild"),
    ("AI Sound", "AI-Ton"),
    ("AV Sync Adjustment", "AV-Sync-Anpassung"),
    ("Above 60 % is good. Below 40 %, streaming may stutter.", "Über 60 % ist gut. Unter 40 % kann Streaming ruckeln."),
    ("Add Camera", "Kamera hinzufügen"),
    ("Address", "Adresse"),
    ("Address of a catalog.json on your own server. Leave empty to use the videos stored on the TV.", "Adresse einer catalog.json auf dem eigenen Server. Leer lassen, um die Videos auf dem Fernseher zu verwenden."),
    ("Adjust Logo Brightness", "Logo-Helligkeit anpassen"),
    ("Adjusts the brightness to the ambient light and overrides your setting.", "Passt die Helligkeit an das Umgebungslicht an und überschreibt die Einstellung."),
    ("Advanced Settings", "Erweiterte Einstellungen"),
    ("All Apps", "Alle Apps"),
    ("All other TV settings.", "Alle weiteren Fernseheinstellungen."),
    ("Analyzes each scene and overrides your picture settings.", "Analysiert jede Szene und überschreibt die Bildeinstellungen."),
    ("App Names", "App-Namen"),
    ("App closed", "App beendet"),
    ("Applies to all inputs and picture modes.", "Gilt für alle Eingänge und Bildmodi."),
    ("Apps keep running.", "Apps laufen weiter."),
    ("Apps, wallpaper, screen saver and cameras.", "Apps, Hintergrund, Bildschirmschoner und Kameras."),
    ("Arrows to move, OK to drop, Back to cancel", "Pfeile verschieben, OK legt ab, Zurück bricht ab"),
    ("Asks GitHub for the latest version.", "Fragt bei GitHub nach der neuesten Version."),
    ("Aspect Ratio", "Bildformat"),
    ("At least one video has to stay on", "Mindestens ein Video muss an bleiben"),
    ("Audio Guidance", "Audioanleitung"),
    ("Auto", "Automatisch"),
    ("Auto Dynamic Contrast", "Automatischer dynamischer Kontrast"),
    ("Auto Genre Selection", "Automatische Genre-Auswahl"),
    ("Auto can cut the brightness in half, whatever you set. Recommended: Off.", "Automatisch kann die Helligkeit unabhängig von der Einstellung halbieren. Empfohlen: Aus."),
    ("Automatic Volume Adjustment", "Automatische Lautstärkeanpassung"),
    ("Automatic picture and brightness adjustment, energy saving.", "Automatische Bild- und Helligkeitsanpassung, Energiesparen."),
    ("Available Networks", "Verfügbare Netzwerke"),
    ("Average of all cores. Usually below 20 % when idle.", "Durchschnitt aller Kerne. Im Leerlauf normalerweise unter 20 %."),
    ("Background analysis for AI Picture and AI Sound.", "Hintergrundanalyse für AI-Bild und AI-Ton."),
    ("Based on CPU, memory and swap memory.", "Basiert auf CPU, Arbeitsspeicher und Auslagerungsspeicher."),
    ("Black Level", "Schwarzwert"),
    ("Block LG Software Updates", "LG-Software-Updates blockieren"),
    ("Bluetooth Device", "Bluetooth-Gerät"),
    ("Bluetooth Soundbar", "Bluetooth-Soundbar"),
    ("Bluetooth headphones and speakers. The remote is not affected.", "Bluetooth-Kopfhörer und -Lautsprecher. Die Fernbedienung ist nicht betroffen."),
    ("Bright Area Dimming (GSR)", "Dimmen heller Bereiche (GSR)"),
    ("Brightness", "Helligkeit"),
    ("Brightness at Night", "Helligkeit nachts"),
    ("Brightness by Day", "Helligkeit tagsüber"),
    ("Brightness, picture mode and Night Mode.", "Helligkeit, Bildmodus und Nachtmodus."),
    ("CPU and memory usage by process.", "CPU- und Speichernutzung nach Prozess."),
    ("CPU, memory and processes.", "CPU, Arbeitsspeicher und Prozesse."),
    ("Cable Plugged In, Not Connected", "Kabel eingesteckt, nicht verbunden"),
    ("Camera", "Kamera"),
    ("Camera Not Available", "Kamera nicht verfügbar"),
    ("Cameras", "Kameras"),
    ("Care Mode", "Pflegemodus"),
    ("Care Recommendations", "Pflegeempfehlungen"),
    ("Check for Updates", "Nach Updates suchen"),
    ("Checking for Updates …", "Suche nach Updates …"),
    ("Children", "Kinder"),
    ("Choose which apps appear on the Home Screen.", "Festlegen, welche Apps auf dem Home-Bildschirm erscheinen."),
    ("Choose which videos play and in which order.", "Festlegen, welche Videos in welcher Reihenfolge abgespielt werden."),
    ("Cinema", "Kino"),
    ("Cinema Zoom", "Kino-Zoom"),
    ("City for the weather. Only this name is sent to Open-Meteo.com.", "Stadt für das Wetter. Nur dieser Name wird an Open-Meteo.com gesendet."),
    ("Clear", "Klar"),
    ("Close", "Schließen"),
    ("Cloudy", "Bewölkt"),
    ("Color Depth", "Farbtiefe"),
    ("Color Gamut", "Farbumfang"),
    ("Color Temperature", "Farbtemperatur"),
    ("Comfort", "Komfort"),
    ("Connected", "Verbunden"),
    ("Connected.", "Verbunden."),
    ("Contrast", "Kontrast"),
    ("Controls the TV from Apple's Home app.", "Steuerung des Fernsehers über Apples Home-App."),
    ("Could not change the input", "Konnte Eingang nicht ändern"),
    ("Could not change the setting", "Konnte die Einstellung nicht ändern"),
    ("Could not save the schedule", "Konnte Zeitplan nicht speichern"),
    ("Critical", "Kritisch"),
    ("Current", "Aktuell"),
    ("Current Panel Brightness", "Aktuelle Panel-Helligkeit"),
    ("Current Version", "Aktuelle Version"),
    ("Current panel brightness: {} %. ", "Aktuelle Panel-Helligkeit: {} %. "),
    ("Custom", "Eigenes Bild"),
    ("Custom Schedule", "Eigene Zeiten"),
    ("Custom shows the picture you sent to the TV with the Offpixel app for Mac.", "Eigenes Bild zeigt das Bild, das mit der Offpixel-App für Mac übertragen wurde."),
    ("Date", "Datum"),
    ("Date and weather above the apps.", "Datum und Wetter über den Apps."),
    ("December", "Dezember"),
    ("Default", "Standard"),
    ("Delete", "Löschen"),
    ("Delete Camera", "Kamera löschen"),
    ("Deleted", "Gelöscht"),
    ("Detected Device", "Erkanntes Gerät"),
    ("Device Type", "Gerätetyp"),
    ("Dims bright static areas. Protects against burn-in.", "Dimmt helle statische Bereiche. Schützt vor Einbrennen."),
    ("Dims the screen and reduces blue light.", "Dimmt den Bildschirm und reduziert Blaulicht."),
    ("Done", "Fertig"),
    ("Downloading", "Wird geladen"),
    ("Downloads the update and restarts Offpixel. This takes a few seconds, and your settings are kept.", "Lädt das Update und startet Offpixel neu. Das dauert einige Sekunden, die Einstellungen bleiben erhalten."),
    ("Drizzle", "Nieselregen"),
    ("Each mode keeps its own picture settings.", "Jeder Modus hat eigene Bildeinstellungen."),
    ("Eco", "Sparmodus"),
    ("Energy Saving Step", "Energiesparen"),
    ("Enter a location to see the weather.", "Gib einen Ort ein, um das Wetter zu sehen."),
    ("Every 2000 hours. Takes about an hour in standby, so keep the TV plugged in.", "Alle 2000 Stunden. Dauert etwa eine Stunde im Standby, daher den Fernseher nicht vom Strom trennen."),
    ("Expert (Bright Room)", "Experte (heller Raum)"),
    ("Expert (Dark Room)", "Experte (dunkler Raum)"),
    ("Extended", "Maximal"),
    ("FILMMAKER MODE Auto Start", "FILMMAKER MODE Auto-Start"),
    ("Fast", "Schnell"),
    ("February", "Februar"),
    ("Fog", "Nebel"),
    ("Forecast", "Vorhersage"),
    ("Fri", "Fr"),
    ("Friday", "Freitag"),
    ("Game Console", "Spielkonsole"),
    ("Game Optimizer", "Spiele-Optimierer"),
    ("Gamma, contrast, noise reduction, color gamut and aspect ratio.", "Gamma, Kontrast, Rauschunterdrückung, Farbumfang und Bildformat."),
    ("General", "Allgemein"),
    ("Gradually dims the screen when the picture does not change. Protects against burn-in.", "Dimmt den Bildschirm allmählich, wenn sich das Bild nicht ändert. Schützt vor Einbrennen."),
    ("HDMI (ARC) Device", "HDMI(ARC)-Gerät"),
    ("HDMI Device", "HDMI-Gerät"),
    ("High", "Hoch"),
    ("High Load", "Hohe Auslastung"),
    ("Home Screen", "Home-Bildschirm"),
    ("Home Screen at Power On", "Home-Bildschirm beim Einschalten"),
    ("Home Theater / Soundbar", "Heimkino / Soundbar"),
    ("Hours the panel has been on.", "Stunden, die das Panel eingeschaltet war."),
    ("IP Address", "IP-Adresse"),
    ("IP Assignment", "IP-Zuweisung"),
    ("If videos stutter, choose Normal.", "Wenn Videos ruckeln, Normal wählen."),
    ("Includes ThinQ, Home Dashboard, Alexa and LG's remote logging. Streaming apps are not affected.", "Umfasst ThinQ, Home Dashboard, Alexa und LGs Fernprotokollierung. Streaming-Apps sind nicht betroffen."),
    ("Input", "Eingabe"),
    ("Input saved", "Eingang gespeichert"),
    ("Inputs", "Eingänge"),
    ("Install Version {}", "Version {} installieren"),
    ("Installing …", "Wird installiert …"),
    ("January", "Januar"),
    ("July", "Juli"),
    ("June", "Juni"),
    ("LG Logo at Power Off", "LG-Logo beim Ausschalten"),
    ("LG Screen Saver Starts After", "LG-Bildschirmschoner startet nach"),
    ("LG Services", "LG-Dienste"),
    ("LG system service", "LG-Systemdienst"),
    ("LG updates remove Offpixel and root access.", "LG-Updates entfernen Offpixel und den Root-Zugriff."),
    ("Language", "Sprache"),
    ("Language of Offpixel. LG menus and apps keep their own.", "Sprache von Offpixel. LG-Menüs und Apps behalten ihre eigene."),
    ("Language, sharing, inputs, power and remote.", "Sprache, Freigabe, Eingänge, Ein/Aus und Fernbedienung."),
    ("Large", "Groß"),
    ("Leave empty to keep the current address.", "Leer lassen, um die aktuelle Adresse zu behalten."),
    ("Lets LG recognize what you watch, for advertising. Recommended: Off.", "Damit erkennt LG für Werbezwecke, was du ansiehst. Empfohlen: Aus."),
    ("Lets a computer with the right key access this TV. Turning it off ends open sessions.", "Ermöglicht einem Computer mit passendem Schlüssel den Zugriff. Beim Ausschalten werden offene Sitzungen beendet."),
    ("Load Average (1 / 5 / 15 min)", "Durchschnittslast (1 / 5 / 15 Min.)"),
    ("Loading …", "Lade …"),
    ("Location", "Ort"),
    ("Logo Light", "Logo-Licht"),
    ("Low", "Niedrig"),
    ("March", "März"),
    ("Maximum uses full peak brightness for SDR and 100 % for HDR. Burn-in protection stays on.", "Maximum nutzt die volle Spitzenhelligkeit für SDR und 100 % für HDR. Der Einbrennschutz bleibt aktiv."),
    ("May", "Mai"),
    ("Medium", "Mittel"),
    ("Memory", "Arbeitsspeicher"),
    ("Memory by Process", "Speicher nach Prozess"),
    ("Memory moved to compressed storage. High usage can slow down apps.", "In komprimierten Speicher ausgelagert. Hohe Auslastung kann Apps verlangsamen."),
    ("Memory used by all web-based apps.", "Von allen webbasierten Apps belegter Speicher."),
    ("Mirrors the screen of Android phones and Windows PCs. Google Pixel phones cannot do this. Also turns on DLNA.", "Überträgt den Bildschirm von Android-Smartphones und Windows-PCs. Google Pixel kann das nicht. Schaltet auch DLNA ein."),
    ("Model", "Modell"),
    ("Model, firmware and running apps.", "Modell, Firmware und laufende Apps."),
    ("Mon", "Mo"),
    ("Monday", "Montag"),
    ("Move", "Verschieben"),
    ("Music", "Musik"),
    ("Name and icon of each HDMI input.", "Name und Symbol jedes HDMI-Eingangs."),
    ("Name of the TV, AirPlay and screen sharing from Android and Windows.", "Name des Fernsehers, AirPlay und Bildschirmübertragung von Android und Windows."),
    ("Native", "Nativ"),
    ("Network", "Netzwerk"),
    ("Network Name", "Netzwerkname"),
    ("New Camera", "Neue Kamera"),
    ("News", "Nachrichten"),
    ("Next Long Pixel Cleaning", "Nächste lange Pixel-Reinigung"),
    ("Next Sunrise", "Nächster Sonnenaufgang"),
    ("Next Sunset", "Nächster Sonnenuntergang"),
    ("Night Mode", "Nachtmodus"),
    ("Night Mode Now", "Nachtmodus jetzt"),
    ("Night Mode Off", "Nachtmodus aus"),
    ("Night Mode On", "Nachtmodus ein"),
    ("Night Mode Schedule", "Nachtmodus-Zeitplan"),
    ("Night Mode controls this automatically.", "Wird vom Nachtmodus automatisch gesteuert."),
    ("No Cameras", "Keine Kameras"),
    ("No Running Apps", "Keine laufenden Apps"),
    ("No internet connection.", "Keine Internetverbindung."),
    ("No networks found", "Keine Netze gefunden"),
    ("Noise Reduction", "Rauschunterdrückung"),
    ("Not Connected", "Nicht verbunden"),
    ("Not enough storage.", "Nicht genug Speicherplatz."),
    ("Not saved", "Nicht gespeichert"),
    ("OLED Care", "OLED-Pflege"),
    ("October", "Oktober"),
    ("Off", "Aus"),
    ("Offpixel is up to date.", "Offpixel ist auf dem neuesten Stand."),
    ("Offpixel restarts in a moment. Do not turn off the TV.", "Offpixel startet gleich neu. Den Fernseher nicht ausschalten."),
    ("Offpixel was updated to version {}", "Offpixel wurde auf Version {} aktualisiert"),
    ("On", "Ein"),
    ("On the Home Screen, the settings button on the remote opens this menu. In apps it opens LG's quick settings.", "Auf dem Home-Bildschirm öffnet die Einstellungstaste der Fernbedienung dieses Menü. In Apps öffnet sie LGs Schnelleinstellungen."),
    ("Open", "Öffnen"),
    ("Open Input", "Eingang öffnen"),
    ("Open LG Network Settings", "LG-Netzwerkeinstellungen öffnen"),
    ("Open LG Settings", "LG-Einstellungen öffnen"),
    ("Optical Out Device", "Optical Out-Gerät"),
    ("Panel Brightness", "Panel-Helligkeit"),
    ("Partly Cloudy", "Teilweise bewölkt"),
    ("Password", "Passwort"),
    ("Peak Brightness", "Größte Helligkeit"),
    ("Performance", "Leistung"),
    ("Picture", "Bild"),
    ("Picture Mode", "Bildmodus"),
    ("Picture processor", "Bildprozessor"),
    ("Pixel Cleaning", "Pixel-Reinigung"),
    ("Pixel cleaning, burn-in protection and usage time.", "Pixel-Reinigung, Einbrennschutz und Betriebsdauer."),
    ("Playback Speed", "Wiedergabegeschwindigkeit"),
    ("Plays screen saver videos behind your apps.", "Spielt Bildschirmschoner-Videos hinter deinen Apps ab."),
    ("Plays videos in random order.", "Spielt Videos in zufälliger Reihenfolge ab."),
    ("Point the camera of a phone at the code to join. Leave the name empty for the network this TV uses.", "Zum Beitreten die Kamera eines Smartphones auf den Code richten. Ohne Namen gilt das Netzwerk dieses Fernsehers."),
    ("Pointer Size", "Zeigergröße"),
    ("Pointer Speed", "Zeigergeschwindigkeit"),
    ("Pointer, settings button and audio guidance.", "Zeiger, Einstellungstaste und Audioanleitung."),
    ("Port", "Anschluss"),
    ("Power", "Ein/Aus und Standby"),
    ("Press OK again to confirm", "Noch einmal OK zum Bestätigen"),
    ("Press OK again to delete", "OK erneut zum Löschen"),
    ("Press OK to turn on or off. Hold OK to move.", "OK schaltet ein oder aus. OK halten zum Verschieben."),
    ("Processes", "Prozesse"),
    ("Processes using the CPU right now.", "Prozesse, die gerade die CPU nutzen."),
    ("Quick Start+, standby light and LG logo.", "Quick Start+, Standby-Licht und LG-Logo."),
    ("RTSP address of the camera, for example rtsp://user:password@camera/stream1", "RTSP-Adresse der Kamera, zum Beispiel rtsp://benutzer:passwort@kamera/stream1"),
    ("Rain", "Regen"),
    ("Reads LG menus aloud for people with low vision.", "Liest LG-Menüs für Menschen mit Sehbehinderung vor."),
    ("Reduce Blue Light", "Weniger Blaulicht"),
    ("Refresh", "Aktualisieren"),
    ("Remote", "Fernbedienung"),
    ("Remote and power", "Fernbedienung/Power"),
    ("Remove from Home Screen", "Vom Home-Bildschirm entfernen"),
    ("Removed. To add it again: Settings > Home Screen > Apps", "Entfernt. Wieder hinzufügen: Einstellungen > Home-Bildschirm > Apps"),
    ("Restart Home Screen", "Home-Bildschirm neu starten"),
    ("Restart TV", "Fernseher neu starten"),
    ("Restarting …", "Neustart …"),
    ("Row Background", "Hintergrund der Reihen"),
    ("Running Apps", "Laufende Apps"),
    ("Running Processes", "Laufende Prozesse"),
    ("Runs automatically in standby after about 4 hours of use.", "Läuft automatisch im Standby nach etwa 4 Stunden Nutzung."),
    ("SSH Server", "SSH-Server"),
    ("SSH, software updates and LG services.", "SSH, Software-Updates und LG-Dienste."),
    ("Same as TV", "Wie Fernseher"),
    ("Sat", "Sa"),
    ("Satellite", "Satellit"),
    ("Saturday", "Samstag"),
    ("Save", "Speichern"),
    ("Saved", "Gespeichert"),
    ("Schedule", "Zeitplan"),
    ("Screen Off", "Bildschirm aus"),
    ("Screen Saver", "Bildschirmschoner"),
    ("Search Again", "Erneut suchen"),
    ("Searching …", "Suche läuft …"),
    ("Selected App", "Ausgewählte App"),
    ("Serial Number", "Seriennummer"),
    ("Set-Top Box", "Set-Top-Box"),
    ("Sets the name and icon of this input.", "Legt Name und Symbol dieses Eingangs fest."),
    ("Settings", "Einstellungen"),
    ("Settings Button Opens This Menu", "Einstellungstaste öffnet dieses Menü"),
    ("Seven, six or five apps in a row.", "Sieben, sechs oder fünf Apps pro Reihe."),
    ("Share Wi-Fi", "WLAN teilen"),
    ("Share of one CPU core. Process ID {}.", "Anteil eines CPU-Kerns. Prozess-ID {}."),
    ("Sharing", "Freigabe"),
    ("Sharpness", "Schärfe"),
    ("Shift", "Umschalt"),
    ("Showers", "Schauer"),
    ("Shows a QR code that lets guests join.", "Zeigt einen QR-Code, mit dem Gäste beitreten können."),
    ("Shows apps running in the background. Press OK to close one.", "Zeigt Apps im Hintergrund. OK schließt eine App."),
    ("Shows nearby Wi-Fi networks with signal strength and security.", "Zeigt WLAN-Netzwerke in der Nähe mit Signalstärke und Sicherheit."),
    ("Shows the LG logo when the TV turns off.", "Zeigt das LG-Logo beim Ausschalten."),
    ("Shuffle", "Zufällige Reihenfolge"),
    ("Signal Strength", "Signalstärke"),
    ("Size, names and background of the tiles.", "Größe, Namen und Hintergrund der Kacheln."),
    ("Slow", "Langsam"),
    ("Slow Motion", "Zeitlupe"),
    ("Small", "Klein"),
    ("Snow", "Schnee"),
    ("Software Update", "Softwareupdate"),
    ("Sound", "Ton"),
    ("Sound Mode", "Tonmodus"),
    ("Sound Out", "Audioausgabe"),
    ("Sound output and sound mode.", "Audioausgabe und Tonmodus."),
    ("Space", "Leerzeichen"),
    ("Sports", "Sport"),
    ("Standby Light", "Standby-Licht"),
    ("Start After", "Starten nach"),
    ("Start Screen Saver Now", "Bildschirmschoner jetzt starten"),
    ("Starts when the Home Screen is idle. Press any button to exit.", "Startet, wenn der Home-Bildschirm nicht verwendet wird. Beliebige Taste zum Beenden."),
    ("Startup Logo", "Startlogo"),
    ("Static Image Dimming (TPC)", "Dimmen bei Standbild (TPC)"),
    ("Stored on this TV only. Point the camera of a phone at the code to join.", "Wird nur auf diesem Fernseher gespeichert. Zum Beitreten die Kamera eines Smartphones auf den Code richten."),
    ("Streaming Box", "Streaming-Box"),
    ("Sun", "So"),
    ("Sunday", "Sonntag"),
    ("Sunny", "Sonnig"),
    ("Sunset", "Sonnenuntergang"),
    ("Sunset and sunrise are estimated from your time zone.", "Sonnenauf- und -untergang werden aus der Zeitzone geschätzt."),
    ("Support for USB cameras.", "Unterstützung für USB-Kameras."),
    ("Swap Memory", "Auslagerungsspeicher"),
    ("TV Name", "Name des Fernsehers"),
    ("TV Speaker", "TV-Lautsprecher"),
    ("TV Speaker + Optical / ARC", "TV-Lautsprecher + Optisch / ARC"),
    ("TV reception", "TV-Empfang"),
    ("Takes about a minute.", "Dauert etwa eine Minute."),
    ("Temperature", "Temperatur"),
    ("The app", "Die App"),
    ("The brightness the panel is driven with right now.", "Die Helligkeit, mit der das Panel gerade angesteuert wird."),
    ("The dark glass behind each row.", "Das dunkle Glas hinter jeder Reihe."),
    ("The download could not be verified and was discarded.", "Der Download konnte nicht überprüft werden und wurde verworfen."),
    ("The download failed. Try again later.", "Der Download ist fehlgeschlagen. Später erneut versuchen."),
    ("The name reported by the device over HDMI-CEC.", "Der Name, den das Gerät über HDMI-CEC meldet."),
    ("The weather is not available right now.", "Das Wetter ist gerade nicht verfügbar."),
    ("There is no place with this name.", "Es gibt keinen Ort mit diesem Namen."),
    ("Thu", "Do"),
    ("Thunderstorm", "Gewitter"),
    ("Thursday", "Donnerstag"),
    ("Tile Size", "Kachelgröße"),
    ("To join a different Wi-Fi network.", "Um ein anderes WLAN-Netzwerk zu verwenden."),
    ("To join, use LG Network Settings.", "Zum Verbinden LG-Netzwerkeinstellungen verwenden."),
    ("Today", "Heute"),
    ("Total Power On Time", "Gesamtbetriebsdauer"),
    ("Try Again", "Erneut versuchen"),
    ("Tue", "Di"),
    ("Tuesday", "Dienstag"),
    ("Turn Night Mode on and off automatically and set its brightness.", "Nachtmodus automatisch ein- und ausschalten und die Helligkeit festlegen."),
    ("Turn Off AI Analysis", "KI-Analyse ausschalten"),
    ("Turn Off At", "Ausschalten um"),
    ("Turn Off Bluetooth Audio", "Bluetooth-Audio ausschalten"),
    ("Turn Off Camera Service", "Kameradienst ausschalten"),
    ("Turn Off LG Cloud and ThinQ", "LG-Cloud und ThinQ ausschalten"),
    ("Turn On At", "Einschalten um"),
    ("Turn off LG services you do not use. You can turn them on again at any time.", "Nicht genutzte LG-Dienste ausschalten. Sie lassen sich jederzeit wieder einschalten."),
    ("Turns on to the Home Screen instead of the last input. An input with a signal stays on screen.", "Startet mit dem Home-Bildschirm statt mit dem letzten Eingang. Ein Eingang mit Signal bleibt sichtbar."),
    ("Turns the TV on faster. Required for Wake-on-LAN.", "Schaltet den Fernseher schneller ein. Erforderlich für Wake-on-LAN."),
    ("Unsecured", "Ungesichert"),
    ("Up and down to move, OK to drop", "Hoch/Runter verschieben, OK legt ab"),
    ("Update Offpixel.", "Offpixel aktualisieren."),
    ("Uptime", "Betriebszeit"),
    ("Used memory without cache. Above 92 %, webOS may close apps.", "Belegter Speicher ohne Cache. Über 92 % kann webOS Apps schließen."),
    ("Values around 13 are normal on this TV, even when idle.", "Werte um 13 sind bei diesem Fernseher auch im Leerlauf normal."),
    ("Version {} did not start. The previous version was restored.", "Version {} ist nicht gestartet. Die vorherige Version wurde wiederhergestellt."),
    ("Very Slow", "Sehr langsam"),
    ("Video Source", "Videoquelle"),
    ("Video Wallpaper", "Videohintergrund"),
    ("Video, music and screen mirroring from iPhone, iPad and Mac.", "Videos, Musik und Bildschirmsynchronisierung von iPhone, iPad und Mac."),
    ("Vivid", "Lebhaft"),
    ("Watch network cameras from the Home Screen.", "Netzwerkkameras vom Home-Bildschirm aus ansehen."),
    ("Weather", "Wetter"),
    ("Weather data by Open-Meteo.com.", "Wetterdaten von Open-Meteo.com."),
    ("Web Apps", "Web-Apps"),
    ("Wed", "Mi"),
    ("Wednesday", "Mittwoch"),
    ("What phones and computers show for this TV.", "So erscheint der Fernseher auf Smartphones und Computern."),
    ("While a care mode is active, all picture settings are locked. Recommended: Off.", "Solange ein Pflegemodus aktiv ist, sind alle Bildeinstellungen gesperrt. Empfohlen: Aus."),
    ("Wi-Fi", "WLAN"),
    ("Wi-Fi Networks", "WLAN-Netzwerke"),
    ("Wi-Fi, wired connection and IP address.", "WLAN, Kabelverbindung und IP-Adresse."),
    ("Window manager", "Fenstermanager"),
    ("Wired Connection (Ethernet)", "Kabelverbindung (Ethernet)"),
    ("You can also turn it on or off from the menu next to the clock.", "Lässt sich auch im Menü neben der Uhr ein- und ausschalten."),
    ("connected", "verbunden"),
    ("empty", "leer"),
    ("in about {} h", "in etwa {} h"),
    ("nothing connected", "nichts angeschlossen"),
    ("qwertyuiop", "qwertzuiop"),
    ("scheduled", "geplant"),
    ("webOS service", "webOS-Dienst"),
    ("zxcvbnm._/", "yxcvbnm._/"),
    ("{} cannot be opened right now", "{} lässt sich gerade nicht öffnen"),
    ("{} of {}", "{} von {}"),
    ("{} · channel {}", "{} · Kanal {}"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_and_free_of_leftovers() {
        assert!(DE.windows(2).all(|w| w[0].0 < w[1].0), "sort by English");
        let source = concat!(
            include_str!("pages.rs"),
            include_str!("menu.rs"),
            include_str!("home.rs"),
            include_str!("widgets.rs"),
            include_str!("main.rs"),
            include_str!("keyboard.rs")
        );
        for (en, _) in DE {
            assert!(source.contains(&format!("\"{en}\"")), "nobody says {en:?}");
        }
    }

    #[test]
    fn every_page_is_translated() {
        // The same in German, or a name.
        const SAME: &str =
            "Name Apps System Homebrew Gamma CPU Internet Firmware Offpixel Gateway eARC \
            Real Motion FILMMAKER AI Super LG Quick Live Status Videos \
            AirPlay Apple Screen Layout Celsius Fahrenheit Widgets";
        let st = crate::pages::State::default();
        for page in crate::pages::all() {
            for row in page.rows(&st) {
                for text in [&row.label, &row.hint] {
                    let name = SAME.contains(text.split([' ', '.']).next().unwrap());
                    assert!(name || find(DE, text) != text, "no German for {text:?}");
                }
            }
        }
    }

    #[test]
    fn unknown_text_passes_through() {
        assert_eq!(find(DE, "Sound"), "Ton");
        assert_eq!(find(DE, "HDMI 1"), "HDMI 1");
        assert_eq!(find(&[], "Sound"), "Sound");
    }

    #[test]
    fn gaps_are_filled_in_order() {
        assert_eq!(fill("{} of {}", &["1", "2"]), "1 of 2");
    }

    #[test]
    fn language_of_the_tv() {
        let info = r#"{"localeInfo":{"locales":{"UI":"de-DE"}}}"#;
        assert_eq!(tv_language(info).as_deref(), Some("de"));
    }
}
