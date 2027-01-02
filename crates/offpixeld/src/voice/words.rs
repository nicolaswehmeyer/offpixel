//! The words the commands are made of, by meaning and language. Folded like everything that is compared: small letters, no
//! accents (`ä` is `a`, `ß` is `ss`). A `*` at the end stands for any ending. A word may mean several things.
//!
//! To add a language, copy a table, translate it, and add it to `LANGUAGES` and to `LANGUAGES` in `model.rs`.

use Meaning::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// Says nothing by itself: please, the, me, a bit.
    Filler,
    /// make, set, turn
    Make,
    Open,
    Close,
    Play,
    Search,
    /// Between a title and an app: on, in.
    On,
    Up,
    Down,
    Loud,
    Quiet,
    /// too (loud)
    Too,
    /// Sound, volume.
    Sound,
    Mute,
    Unmute,
    Off,
    /// Switch off, in one word.
    SwitchOff,
    Tv,
    Pause,
    Resume,
    /// Film, series, video, playback: what the keys act on.
    Thing,
    Forward,
    Rewind,
    Back,
    Next,
    Previous,
    Input,
    Home,
    /// A question or a "not": never a command.
    Question,
}

pub type Words = &'static [(Meaning, &'static str)];

pub fn of(language: &str) -> Words {
    match language {
        "de" => DE,
        "fr" => FR,
        "es" => ES,
        _ => EN,
    }
}

const EN: Words = &[
    (Filler, "please the a an my me now just can could you would to it its it's is this that that's bit little some of i want would like let's lets let us hey and then again at by percent"),
    (Make, "make set turn put switch change go take"),
    (Open, "open start launch run show switch go"),
    (Close, "close quit exit"),
    (Play, "play watch start put show see"),
    (Search, "search find look"),
    (On, "on in with using via for"),
    (Up, "up louder higher raise increase more"),
    (Down, "down quieter lower softer decrease reduce less"),
    (Loud, "loud"),
    (Quiet, "quiet low soft silent"),
    (Too, "too"),
    (Sound, "volume sound audio"),
    (Mute, "mute silence"),
    (Unmute, "unmute"),
    (Off, "off"),
    (SwitchOff, "shutdown"),
    (Tv, "tv television telly"),
    (Pause, "pause stop hold"),
    (Resume, "resume continue unpause keep"),
    (Thing, "movie film series show episode video music song playback playing watching"),
    (Forward, "forward forwards fast-forward skip ahead fast"),
    (Rewind, "rewind"),
    (Back, "back backwards return"),
    (Next, "next"),
    (Previous, "previous last"),
    (Input, "hdmi input hdme admi hdm"),
    (Home, "home homescreen screen main menu"),
    (Question, "what what's who who's when where why how which not don't dont never"),
];

const DE: Words = &[
    (Filler, "bitte mal doch den die das der dem ein eine einen mir mich uns ich es jetzt ist sich bisschen etwas wenig kannst du konntest mochte will gerne gern und dann wieder noch prozent um stelle von hey"),
    (Make, "mach* stell* setz* schalt* schalk* dreh* wechs* geh* tu regel*"),
    (Open, "offne* start* ruf* zeig* wechs* geh* mach*"),
    (Close, "schliess schliesse schliessen beende beenden verlasse verlassen"),
    (Play, "spiel* abspiel* schau* guck* start* zeig* seh* lauf*"),
    (Search, "such* find*"),
    (On, "auf bei in im zu zum zur uber mit an nach"),
    (Up, "lauter hoher hoch rauf erhoh* mehr"),
    (Down, "leiser runter niedriger tiefer weniger verringer* reduzier* senk*"),
    (Loud, "laut"),
    (Quiet, "leise"),
    (Too, "zu"),
    (Sound, "lautstark* ton sound volumen"),
    (Mute, "stumm* lautlos ruhe"),
    (Unmute, "entstumm*"),
    (Off, "aus ab"),
    (SwitchOff, "ausschalt* abschalt* ausmach*"),
    (Tv, "fernseh* tv gerat glotze"),
    (Pause, "paus* stopp* stop anhalt* halt*"),
    (Resume, "weiter* fortsetz* fort fortfahr*"),
    (Thing, "film* serie* folge* video* musik lied* wiedergabe sendung"),
    (Forward, "vor vorspul* vorwart* spul* uberspring*"),
    (Rewind, "zuruckspul*"),
    (Back, "zuruck*"),
    (Next, "nachst*"),
    (Previous, "vorherig* vorig* letzt*"),
    (Input, "hdmi eingang hdme admi hdm"),
    (Home, "startbildschirm startseite hause home hauptmenu menu"),
    (Question, "was wer wann wo warum wieso wie welch* nicht kein* nie"),
];

const FR: Words = &[
    (Filler, "s'il te vous plait le la les l' un une des de du d' moi me peu maintenant c'est est ce cette je veux voudrais peux tu et puis encore pour cent svp"),
    (Make, "met* mettre fais faire regle* chang* pass* va vas aller"),
    (Open, "ouvr* lanc* demarr* affich* va vas"),
    (Close, "ferm* quitt*"),
    (Play, "jou* lanc* regard* mont* lis lire met* mettre"),
    (Search, "cherch* recherch* trouv*"),
    (On, "sur dans avec a au en"),
    (Up, "fort augment* hauss* plus haut"),
    (Down, "moins baiss* diminu* bas"),
    (Loud, "fort bruyant"),
    (Quiet, "doucement faible bas"),
    (Too, "trop"),
    (Sound, "son volume"),
    (Mute, "muet silence"),
    (Unmute, "retabli*"),
    (Off, "coupe coupes coupez couper etein* eteindre"),
    (SwitchOff, "etein* eteindre"),
    (Tv, "tele television televiseur tv"),
    (Pause, "pause arret* stop stopp*"),
    (Resume, "repren* reprendre continu* reprise"),
    (Thing, "film* serie* episode video* musique chanson lecture"),
    (Forward, "avanc* avant avance"),
    (Rewind, "rembobin* recul*"),
    (Back, "retour* arriere reviens"),
    (Next, "suivant* prochain*"),
    (Previous, "precedent*"),
    (Input, "hdmi entree source admi hdm"),
    (Home, "accueil menu ecran"),
    (Question, "quoi que quel* qui quand ou pourquoi comment combien pas ne n' jamais"),
];

const ES: Words = &[
    (Filler, "por favor el la los las lo un una de del me mi poco ahora es esta este esto quiero quisiera puedes y luego otra vez ciento"),
    (Make, "pon* haz ajust* cambi* ve ir pasa"),
    (Open, "abr* inici* lanz* muestr* ve ir"),
    (Close, "cierra cierre cerrar sal salir"),
    (Play, "reproduc* pon* ver mira* inici*"),
    (Search, "busc* encuentr*"),
    (On, "en con a al para"),
    (Up, "sub* alto aument* mas fuerte"),
    (Down, "baj* menos reduc* disminu*"),
    (Loud, "alto fuerte"),
    (Quiet, "bajo flojo"),
    (Too, "demasiado muy"),
    (Sound, "volumen sonido"),
    (Mute, "silenci* mudo mute"),
    (Unmute, "activ*"),
    (Off, "apag* quit*"),
    (SwitchOff, "apag*"),
    (Tv, "tele television televisor tv"),
    (Pause, "paus* par* deten*"),
    (Resume, "continu* reanud* sigue seguir"),
    (Thing, "pelicula serie episodio capitulo video* musica cancion reproduccion"),
    (Forward, "adelant* avanz* adelante"),
    (Rewind, "rebobin* retroced*"),
    (Back, "atras volver vuelve"),
    (Next, "siguiente proxim*"),
    (Previous, "anterior"),
    (Input, "hdmi entrada admi hdm"),
    (Home, "inicio casa menu pantalla principal"),
    (Question, "que quien cuando donde cual por como cuanto no nunca"),
];

/// Numbers the recogniser writes as words.
pub fn number(word: &str) -> Option<u32> {
    if let Ok(n) = word.parse() {
        return Some(n);
    }
    const ALL: &[(u32, &str)] = &[
        (0, "zero null zero cero"),
        (1, "one eins un uno"),
        (2, "two zwei zwo deux dos"),
        (3, "three drei trois tres"),
        (4, "four vier quatre cuatro"),
        (5, "five funf cinq cinco"),
        (6, "six sechs seis"),
        (7, "seven sieben sept siete"),
        (8, "eight acht huit ocho"),
        (9, "nine neun neuf nueve"),
        (10, "ten zehn dix diez"),
        (12, "twelve zwolf douze doce"),
        (15, "fifteen funfzehn quinze quince"),
        (20, "twenty zwanzig vingt veinte"),
        (25, "funfundzwanzig veinticinco"),
        (30, "thirty dreissig trente treinta"),
        (40, "forty vierzig quarante cuarenta"),
        (50, "fifty funfzig cinquante cincuenta"),
        (60, "sixty sechzig soixante sesenta"),
        (70, "seventy siebzig setenta"),
        (80, "eighty achtzig ochenta"),
        (90, "ninety neunzig noventa"),
        (100, "hundred hundert cent cien"),
    ];
    ALL.iter()
        .find(|(_, words)| words.split(' ').any(|w| w == word))
        .map(|(n, _)| *n)
}

/// What a recogniser that has to guess should think of first. Kept short: every word here makes others less likely.
pub fn expected(language: &str) -> &'static [&'static str] {
    match language {
        "de" => &[
            "lauter",
            "leiser",
            "stumm",
            "Pause",
            "weiter",
            "vorspulen",
            "zurückspulen",
            "HDMI 1",
            "HDMI 2",
            "HDMI 3",
            "HDMI 4",
        ],
        "fr" => &[
            "plus fort",
            "moins fort",
            "muet",
            "pause",
            "avance",
            "HDMI 1",
            "HDMI 2",
            "HDMI 3",
            "HDMI 4",
        ],
        "es" => &[
            "sube", "baja", "silencio", "pausa", "HDMI 1", "HDMI 2", "HDMI 3", "HDMI 4",
        ],
        _ => &[
            "louder", "quieter", "mute", "pause", "resume", "rewind", "HDMI 1", "HDMI 2", "HDMI 3",
            "HDMI 4",
        ],
    }
}
