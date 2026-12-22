//! User-facing text. The code speaks English; other languages are tables from the English text to theirs.
//! What a table does not know stays English, so names and numbers simply pass through.
//!
//! To add a language, copy `DE`, translate it and add it to `table`.

use std::sync::OnceLock;

type Table = &'static [(&'static str, &'static str)];

static ACTIVE: OnceLock<Table> = OnceLock::new();

fn table(language: &str) -> Table {
    match language {
        "de" => DE,
        _ => &[],
    }
}

/// Use the language of the TV's own menus.
pub fn init() {
    let language = std::fs::read_to_string("/var/luna/preferences/localeInfo")
        .ok()
        .and_then(|s| tv_language(&s))
        .unwrap_or_default();
    let _ = ACTIVE.set(table(&language));
}

fn tv_language(info: &str) -> Option<String> {
    let info = oxo_json::parse(info).ok()?;
    let locale = info.path(&["localeInfo", "locales", "UI"])?.as_str()?;
    Some(locale.split('-').next()?.to_owned())
}

pub fn tr(text: &str) -> &str {
    find(ACTIVE.get().copied().unwrap_or_default(), text)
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
    ("(hidden network)", "(verstecktes Netz)"),
    ("-50 is warm and the accurate setting in the cinema modes.", "-50 ist warm und in den Kino-Modi die farbtreue Einstellung."),
    (".", ","),
    ("0 to 10 is neutral. More draws artificial edges.", "0 bis 10 ist neutral. Mehr zeichnet künstliche Kanten."),
    ("10 min", "10 Min."),
    ("15 min", "15 Min."),
    ("2 min", "2 Min."),
    ("30 min", "30 Min."),
    ("5 min", "5 Min."),
    ("50 is correct. Higher lifts black, lower swallows dark detail.", "50 ist richtig. Höher hellt Schwarz auf, niedriger verschluckt dunkle Details."),
    ("60 min", "60 Min."),
    ("A full restart, about 90 seconds.", "Vollständiger Neustart, etwa 90 Sekunden."),
    ("A picture mode of its own with scene detection. Overrides your picture values.", "Eigener Bildmodus mit Szenenerkennung. Überlagert die manuellen Bildwerte."),
    ("AI Picture Pro, AI brightness, energy saving. They dim on their own; off is usually right.", "AI Picture Pro, AI-Helligkeit, Energiesparen. Diese Automatiken dimmen eigenmächtig; aus ist richtig."),
    ("AI analysis off", "KI-Analyse aus"),
    ("AI brightness", "AI-Helligkeit"),
    ("AI genre selection", "AI-Genreauswahl"),
    ("AI picture features", "KI-Bildfunktionen"),
    ("AI sound", "AI-Ton"),
    ("AV sync", "AV-Synchronisation"),
    ("Above 60 % is good, below 40 % streaming may stutter.", "Über 60 % ist gut, unter 40 % wird Streaming ruckelig."),
    ("Access from a computer, with a key. Off also ends open sessions.", "Zugang vom Computer aus, per Schlüssel. Aus beendet auch offene Sitzungen."),
    ("Add camera", "Kamera hinzufügen"),
    ("Address", "Adresse"),
    ("Address of a catalog.json on your own server. Empty: no videos.", "Adresse einer catalog.json auf dem eigenen Server. Leer: ohne Videos."),
    ("Advanced", "Erweitert"),
    ("All good", "Alles in Ordnung"),
    ("An LG update would remove root and this home screen.", "Ein LG-Update würde Root und diese Oberfläche entfernen."),
    ("App closed", "App beendet"),
    ("Apple Home off", "Apple Home aus"),
    ("Apps, background, screensaver and cameras.", "Apps, Hintergrund, Bildschirmschoner und Kameras."),
    ("Arrows to move, OK to drop, Back to cancel", "Pfeile verschieben, OK legt ab, Zurück bricht ab"),
    ("Aspect ratio", "Bildformat"),
    ("Assigned by", "Bezug"),
    ("At least one video has to stay on", "Mindestens ein Video muss an bleiben"),
    ("Audio guidance (read aloud)", "Audio-Hinweise (Vorlesen)"),
    ("Automatic", "Automatisch"),
    ("Automatic volume", "Automatische Lautstärke"),
    ("Average of all cores. High for a moment when an app starts, below 20 % when idle.", "Mittel über alle Kerne. Beim Start einer App kurz hoch, im Leerlauf unter 20 %."),
    ("Balanced", "Ausgewogen"),
    ("Black level", "Schwarzwert"),
    ("Block LG updates", "LG-Updates blockieren"),
    ("Bluetooth audio off", "Bluetooth-Audio aus"),
    ("Bluetooth device", "Bluetooth-Gerät"),
    ("Bluetooth headphones and speakers. The remote stays connected.", "Kopfhörer und Lautsprecher per Bluetooth. Die Fernbedienung bleibt verbunden."),
    ("Bluetooth soundbar", "Bluetooth-Soundbar"),
    ("Brightness", "Helligkeit"),
    ("Brightness at the panel", "Helligkeit am Panel"),
    ("Brightness, night mode, panel output and picture modes.", "Helligkeit, Nachtmodus, Panel-Leistung und Bildmodi."),
    ("Busy", "Unter Last"),
    ("CPU share and memory of every process, live.", "CPU-Anteil und Speicher je Prozess, live."),
    ("Cable", "Kabel"),
    ("Camera", "Kamera"),
    ("Camera not reachable", "Kamera nicht erreichbar"),
    ("Camera service off", "Kamera-Dienst aus"),
    ("Cameras", "Kameras"),
    ("Care profile", "Pflegeprofil"),
    ("Children", "Kinder"),
    ("Cinema", "Kino"),
    ("Cinema zoom", "Kino-Zoom"),
    ("Colour", "Farbtiefe"),
    ("Colour gamut", "Farbraum"),
    ("Colour temperature", "Farbtemperatur"),
    ("Comfort", "Komfort"),
    ("Connected", "Verbunden"),
    ("Connected.", "Verbunden."),
    ("Contrast", "Kontrast"),
    ("Could not change the input", "Konnte Eingang nicht ändern"),
    ("Could not change the setting", "Konnte die Einstellung nicht ändern"),
    ("Could not save the schedule", "Konnte Zeitplan nicht speichern"),
    ("Critical", "Kritisch"),
    ("Default", "Standard"),
    ("Delete", "Löschen"),
    ("Delete camera", "Kamera löschen"),
    ("Deleted", "Gelöscht"),
    ("Detected device", "Erkanntes Gerät"),
    ("Device type", "Gerätetyp"),
    ("Dim channel logos", "Senderlogos dimmen"),
    ("Dimmed and with less blue. Daytime brightness returns when you turn it off.", "Gedimmt und mit weniger Blau. Beim Ausschalten kommt die Tageshelligkeit zurück."),
    ("Dims bright areas that do not move. Protects against burn-in.", "Dimmt stehende helle Stellen. Schützt vor Einbrennen."),
    ("Dims slowly when the picture stands still for long. Protects against burn-in.", "Dimmt langsam, wenn das Bild lange stillsteht. Schützt vor Einbrennen."),
    ("Done", "Fertig"),
    ("Dynamic contrast", "Dynamischer Kontrast"),
    ("Energy and standby", "Energie und Standby"),
    ("Energy saving", "Energiesparen"),
    ("Every 2000 hours, takes about an hour in standby. Keep the TV plugged in.", "Alle 2000 Stunden, dauert rund eine Stunde im Standby. Dafür am Strom lassen."),
    ("Every mode has its own values. After a change all rows show those of the new mode.", "Jeder Modus hat eigene Werte. Nach dem Wechsel laden alle Zeilen den neuen Modus."),
    ("Every video on or off. To sort, hold OK, move up or down, then OK.", "Ein/Aus je Video. Reihenfolge: OK gedrückt halten, Hoch/Runter, OK legt ab."),
    ("Expert (bright room)", "Experte (hell)"),
    ("Expert (dark room)", "Experte (dunkel)"),
    ("Extended", "Maximal"),
    ("FILMMAKER mode automatically", "FILMMAKER-Modus automatisch"),
    ("Fast", "Schnell"),
    ("Fixed times", "Feste Zeiten"),
    ("For everything that is missing here.", "Für alles, was hier fehlt."),
    ("Game", "Spiel"),
    ("Game console", "Spielkonsole"),
    ("Gamma, dynamics, noise reduction, colour gamut, aspect ratio.", "Gamma, Dynamik, Rauschunterdrückung, Farbraum, Bildformat."),
    ("General", "Allgemein"),
    ("HDMI device", "HDMI-Gerät"),
    ("High", "Hoch"),
    ("High load with little CPU is normal: LG's kernel drivers wait for I/O all the time.", "Hohe Last trotz wenig CPU: LG-Kerneltreiber warten dauerhaft auf I/O, das ist normal."),
    ("Home screen", "Startbildschirm"),
    ("Home screen at power-on", "Beim Einschalten Startbildschirm"),
    ("Home theatre / soundbar", "Heimkino / Soundbar"),
    ("Hours the panel has been lit.", "Stunden, in denen das Panel geleuchtet hat."),
    ("IP address", "IP-Adresse"),
    ("If the TV wakes up on an HDMI input without a signal, it goes to the home screen. Inputs with a signal stay.", "Landet der TV auf einem HDMI-Eingang ohne Signal, wechselt er zum Startbildschirm. Eingänge mit Signal bleiben."),
    ("In use without buffers and cache. From 92 % webOS restricts apps.", "Belegt ohne Puffer und Cache. Ab 92 % drosselt webOS Apps."),
    ("Input", "Eingabe"),
    ("Input saved", "Eingang gespeichert"),
    ("Inputs", "Eingänge"),
    ("Inputs, energy and remote.", "Eingänge, Energie und Fernbedienung."),
    ("It keeps computing otherwise, even with every AI picture feature off.", "Rechnet sonst dauernd mit, auch wenn alle KI-Bildfunktionen aus sind."),
    ("Joining with a password only works in LG's network dialog.", "Verbinden mit Passwort geht nur über LGs Netzwerkdialog."),
    ("Judged from CPU, memory and swap.", "Bewertung aus CPU, Arbeitsspeicher und Auslagerung."),
    ("LG cloud and ThinQ off", "LG-Cloud und ThinQ aus"),
    ("LG cloud, ThinQ dashboard, remote logging and Alexa adapter. Apps are not affected.", "LG-Cloud, ThinQ-Startseite, Fernprotokoll und Alexa-Adapter. Keine Auswirkung auf Apps."),
    ("LG logo at power-off", "LG-Logo beim Ausschalten"),
    ("LG screensaver after", "LG-Bildschirmschoner nach"),
    ("LG services", "LG-Dienste"),
    ("LG system service", "LG-Systemdienst"),
    ("LG's service for USB cameras.", "LGs Dienst für USB-Kameras."),
    ("LG's voice output for people with low vision: reads LG's menus aloud and changes the pointer. Usually off.", "LGs Sprachausgabe für Sehbehinderte: liest LG-Menüs vor und ändert den Zeiger. Normal: aus."),
    ("Large", "Groß"),
    ("Leave it empty to keep the stored address.", "Leer lassen, um die gespeicherte Adresse zu behalten."),
    ("Leave it off: an active profile locks all picture values, in LG's menu too.", "Aus lassen: Ein aktives Profil sperrt alle Bildwerte, auch im LG-Menü."),
    ("Leave it off: on Automatic the TV halves the brightness whatever you set (measured: 38 instead of 80 %).", "Aus lassen: Auf Automatisch halbiert der TV die Helligkeit, egal was eingestellt ist (gemessen: 38 statt 80 %)."),
    ("Leave it off: otherwise LG analyses the picture for advertising.", "Aus lassen: LG analysiert sonst das Bild für Werbung."),
    ("Less blue light", "Weniger Blaulicht"),
    ("Live Plus (content recognition)", "Live Plus (Werbe-Erkennung)"),
    ("Load (1 / 5 / 15 min)", "Last (1 / 5 / 15 min)"),
    ("Load, memory and running processes.", "Auslastung, Speicher und laufende Prozesse."),
    ("Loading …", "Lade …"),
    ("Loads the home screen again. Apps keep running.", "Lädt die Oberfläche neu, Apps laufen weiter."),
    ("Logo at start", "Logo beim Start"),
    ("Logo light", "Logo-Licht"),
    ("Looking for networks …", "Suche Netze …"),
    ("Looks for networks and shows signal strength and encryption.", "Sucht Netze und zeigt Signalstärke und Verschlüsselung."),
    ("Low", "Niedrig"),
    ("Manage videos", "Videos verwalten"),
    ("Maximum: full peak brightness for normal TV as well, HDR always at 100 %. Burn-in protection stays on.", "Maximum: volle Spitzenhelligkeit auch für normales Fernsehen, HDR immer mit 100 %. Der Einbrennschutz bleibt an."),
    ("Measured at the panel right now: {} %. ", "Gerade am Panel gemessen: {} %. "),
    ("Medium", "Mittel"),
    ("Memory", "Arbeitsspeicher"),
    ("Memory moved out of the way. A lot of it makes apps sluggish.", "Ausgelagerter Speicher. Viel Auslagerung macht Apps träge."),
    ("Memory of all web processes. Oxolight itself is not one of them.", "Speicher aller Web-Prozesse. Oxolight selbst gehört nicht dazu."),
    ("Memory per process", "Speicher je Prozess"),
    ("Miracast and DLNA off", "Miracast und DLNA aus"),
    ("Model", "Modell"),
    ("Model, firmware and running apps.", "Modell, Firmware und laufende Apps."),
    ("Move", "Verschieben"),
    ("Moving background", "Bewegter Hintergrund"),
    ("Music", "Musik"),
    ("Name and symbol of every HDMI input.", "Name und Symbol je HDMI-Eingang."),
    ("Native", "Nativ"),
    ("Network", "Netzwerk"),
    ("New camera", "Neue Kamera"),
    ("News", "Nachrichten"),
    ("Next long pixel cleaning", "Nächste große Pixelpflege"),
    ("Next sunrise", "Nächster Sonnenaufgang"),
    ("Next sunset", "Nächster Sonnenuntergang"),
    ("Night mode", "Nachtmodus"),
    ("Night mode now", "Nachtmodus jetzt"),
    ("Night mode off", "Nachtmodus aus"),
    ("Night mode on: warm and dimmed", "Nachtmodus an: warm und gedimmt"),
    ("Night mode schedule", "Nachtmodus-Zeitplan"),
    ("Night mode switches this by itself.", "Schaltet der Nachtmodus selbst ein und aus."),
    ("No apps in the background", "Keine Apps im Hintergrund"),
    ("No camera yet", "Noch keine Kamera"),
    ("No networks found", "Keine Netze gefunden"),
    ("Noise reduction", "Rauschunterdrückung"),
    ("Not plugged in", "Nicht eingesteckt"),
    ("Not reachable", "Nicht erreichbar"),
    ("Not saved", "Nicht gespeichert"),
    ("OK turns it on or off, hold OK to move it.", "OK schaltet ein und aus, OK halten verschiebt."),
    ("OLED care", "OLED-Pflege"),
    ("OLED light at night", "OLED-Licht nachts"),
    ("OLED light by day", "OLED-Licht tagsüber"),
    ("Off", "Aus"),
    ("Off at (fixed times)", "Aus um (feste Zeiten)"),
    ("Off: LG no longer shows its logo when the TV turns off.", "Aus: LG zeichnet beim Ausschalten kein eigenes Logo mehr."),
    ("Off: in the order of the list.", "Aus: in der Reihenfolge der Liste."),
    ("On", "An"),
    ("On at (fixed times)", "Ein um (feste Zeiten)"),
    ("On the home screen the gear key of the remote opens this menu instead of LG's. In apps LG's quick menu stays.", "Auf dem Startbildschirm öffnet die Zahnrad-Taste dieses Menü statt LGs. In Apps bleibt LGs Schnellmenü."),
    ("Open", "Öffnen"),
    ("Open LG network settings", "LG-Netzwerkeinstellungen öffnen"),
    ("Open LG settings", "LG-Einstellungen öffnen"),
    ("Open input", "Eingang öffnen"),
    ("Optical", "Optisch"),
    ("Overall", "Gesamtzustand"),
    ("Panel hours", "Laufzeit"),
    ("Panel hours, pixel cleaning and burn-in protection.", "Laufzeit, Pixelpflege und Einbrennschutz."),
    ("Panel output", "Panel-Leistung"),
    ("Peak brightness", "Größte Helligkeit"),
    ("Performance", "Leistung"),
    ("Picture and display", "Bild und Display"),
    ("Picture mode", "Bildmodus"),
    ("Picture processor", "Bildprozessor"),
    ("Pixel cleaning", "Pixelpflege"),
    ("Plugged in, not connected", "Eingesteckt, nicht verbunden"),
    ("Pointer and audio guidance.", "Zeiger und Audio-Hinweise."),
    ("Pointer size", "Zeigergröße"),
    ("Pointer speed", "Zeigergeschwindigkeit"),
    ("Port", "Anschluss"),
    ("Press OK again to confirm", "Noch einmal OK zum Bestätigen"),
    ("Press OK again to delete", "OK erneut zum Löschen"),
    ("Processes", "Prozesse"),
    ("Processes that are really computing right now.", "Prozesse, die gerade wirklich rechnen."),
    ("Protective dimming (TPC)", "Schutzdimmung (TPC)"),
    ("Quick Start+, standby light, logo light, LG logo at power-off.", "Quick Start+, Standby-Licht, Logo-Licht, LG-Logo beim Ausschalten."),
    ("Quit", "Beenden"),
    ("Reachable", "Erreichbar"),
    ("Receiver / set-top box", "Receiver / Set-Top-Box"),
    ("Refresh", "Aktualisieren"),
    ("Remote", "Fernbedienung"),
    ("Remote and power", "Fernbedienung/Power"),
    ("Remove from home", "Kachel entfernen"),
    ("Removed. Settings > Home screen > Apps brings it back.", "Entfernt. Zurückholen unter Einstellungen > Startbildschirm > Apps."),
    ("Restart TV", "Fernseher neu starten"),
    ("Restart home screen", "Oberfläche neu starten"),
    ("Restarting …", "Neustart …"),
    ("Running apps", "Laufende Apps"),
    ("Running processes", "Laufbereite Prozesse"),
    ("Runs by itself in standby, about every 4 hours of use.", "Läuft von selbst im Standby, etwa alle 4 Stunden Laufzeit."),
    ("SSH server", "SSH-Server"),
    ("SSH, updates and LG services.", "SSH, Updates und LG-Dienste."),
    ("Satellite", "Satellit"),
    ("Save", "Speichern"),
    ("Saved", "Gespeichert"),
    ("Schedule", "Zeitplan"),
    ("Screen off", "Bildschirm aus"),
    ("Screen sharing from Android and Windows. AirPlay and USB stay.", "Bildschirmfreigabe von Android und Windows. AirPlay und USB bleiben."),
    ("Screensaver", "Bildschirmschoner"),
    ("Screensaver after", "Bildschirmschoner nach"),
    ("Screensaver videos behind the apps instead of a soft glow. Only plays while the home screen is visible.", "Bildschirmschoner-Videos statt Farbschein hinter den Apps. Läuft nur, solange der Startbildschirm sichtbar ist."),
    ("Search again", "Erneut suchen"),
    ("Serial number", "Seriennummer"),
    ("Sets symbol and name, also in the menu next to the clock.", "Setzt Symbol und Namen, auch im Menü neben der Uhr."),
    ("Settings", "Einstellungen"),
    ("Settings key opens this menu", "Einstellungstaste öffnet dieses Menü"),
    ("Share of one core over the last 0.4 s. PID {}.", "Anteil eines Kerns in den letzten 0,4 s. PID {}."),
    ("Sharpness", "Schärfe"),
    ("Shift", "Umschalt"),
    ("Show care recommendations", "Pflegeempfehlungen anzeigen"),
    ("Show the picture of a network camera from a tile.", "Zeigt das Bild einer Netzwerkkamera über eine Kachel."),
    ("Shows what runs in the background. OK quits an app.", "Zeigt, was im Hintergrund läuft. OK beendet eine App."),
    ("Shuffle", "Zufällige Reihenfolge"),
    ("Signal strength", "Signalstärke"),
    ("Slow", "Langsam"),
    ("Slow motion", "Zeitlupe"),
    ("Slower than normal is interpolated by the TV. Leave it on Normal if it stutters.", "Langsamer als normal wird vom TV interpoliert. Wenn es ruckelt, auf Normal lassen."),
    ("Small", "Klein"),
    ("Sound", "Ton"),
    ("Sound mode", "Tonmodus"),
    ("Sound output", "Tonausgabe"),
    ("Sound output, sound mode and sync.", "Tonausgabe, Tonmodus und Synchronisation."),
    ("Space", "Leerzeichen"),
    ("Speed", "Geschwindigkeit"),
    ("Sports", "Sport"),
    ("Standby light", "Standby-Licht"),
    ("Start screensaver now", "Bildschirmschoner jetzt starten"),
    ("Start with the home screen", "Start mit Startbildschirm"),
    ("Starts when the home screen is idle. Any key ends it.", "Startet nach Leerlauf auf dem Startbildschirm. Jede Taste beendet ihn."),
    ("Stop services by group. Takes effect at once and at every start. Can be undone at any time.", "Dienste nach Gruppen stoppen. Wirkt sofort und bei jedem Start. Jederzeit umkehrbar."),
    ("Streaming box", "Streaming-Box"),
    ("Stress reduction (GSR)", "Stressausgleich (GSR)"),
    ("Sunset", "Sonnenuntergang"),
    ("Sunset is calculated on the TV from its time zone.", "Den Sonnenuntergang berechnet der TV selbst aus seiner Zeitzone."),
    ("Swap", "Auslagerung"),
    ("Switch it by hand from the menu next to the clock.", "Von Hand im Menü neben der Uhr."),
    ("TV + optical / ARC", "TV + Optisch / ARC"),
    ("TV reception", "TV-Empfang"),
    ("TV speakers", "TV-Lautsprecher"),
    ("Takes effect at once, on every input and in every picture mode.", "Wirkt sofort und in allen Eingängen und Bildmodi."),
    ("The TV in Apple's Home app. AirPlay stays on.", "Der Fernseher in Apples Home-App. AirPlay bleibt an."),
    ("The app", "Die App"),
    ("The camera's stream, usually rtsp://user:password@address/path. Its manual names the path.", "Der Videostream der Kamera, meist rtsp://benutzer:passwort@adresse/pfad. Den Pfad nennt ihre Anleitung."),
    ("The light sensor sets the brightness and overrides the OLED light.", "Lichtsensor regelt die Helligkeit und übersteuert das OLED-Licht."),
    ("The name the device reports over HDMI-CEC.", "Name, den das Gerät selbst über HDMI-CEC meldet."),
    ("To change the Wi-Fi network with its password.", "Zum Wechseln des WLANs mit Passwort-Eingabe."),
    ("Turns on fast, needed for Wake-on-LAN.", "Schnelles Einschalten, nötig für Wake-on-LAN."),
    ("Unneeded LG services", "Unnötige LG-Dienste"),
    ("Up and down to move, OK to drop", "Hoch/Runter verschieben, OK legt ab"),
    ("Uptime", "Betriebszeit"),
    ("Very slow", "Sehr langsam"),
    ("Video source", "Videoquelle"),
    ("Vivid", "Lebhaft"),
    ("Web apps", "Web-Apps"),
    ("What the picture processor really drives the panel with, not what is set.", "Womit der Bildprozessor das Panel wirklich ansteuert, nicht was eingestellt ist."),
    ("When night mode comes and goes by itself, and how bright it is.", "Wann der Nachtmodus von selbst kommt und geht und wie hell er ist."),
    ("When the home screen starts.", "Wenn die Oberfläche startet."),
    ("Which apps have a tile on the home screen.", "Welche Apps eine Kachel auf dem Startbildschirm haben."),
    ("Wi-Fi", "WLAN"),
    ("Wi-Fi networks", "WLAN-Netze"),
    ("Wi-Fi networks in range", "WLAN-Netze in Reichweite"),
    ("Wi-Fi, signal strength and addresses.", "WLAN, Signalstärke und Adressen."),
    ("Window manager", "Fenstermanager"),
    ("connected", "verbunden"),
    ("empty", "leer"),
    ("in about {} h", "in etwa {} h"),
    ("in use (RSS)", "belegt (RSS)"),
    ("nothing connected", "nichts angeschlossen"),
    ("open", "offen"),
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
            "Name Apps System Homebrew Gamma CPU Internet Firmware Oxolight Gateway eARC \
            Real Motion FILMMAKER AI Super LG Quick";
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
