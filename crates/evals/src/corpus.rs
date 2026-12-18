//! A synthetic, multilingual and reproducible corpus: the same seed always gives the same users,
//! facts, documents, questions and conversations.
//!
//! Each user gets personal facts (some about people they know), distractors that reuse the same
//! names and places (hard negatives), two documents in their language, questions in their
//! language and in another one (cross-lingual), and a conversation that moves between topics with
//! the topic of each message known (for the context router).

use serde::Serialize;

/// Languages covered by the corpus.
pub const LANGS: [&str; 5] = ["en", "fr", "it", "es", "de"];

/// Deterministic pseudo-random numbers (SplitMix64): no dependency, stable across platforms.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// Fisher–Yates.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

const CITIES: [&str; 16] = [
    "Lyon", "Porto", "Bologna", "Valencia", "Leipzig", "Nantes", "Ghent", "Graz", "Toulouse", "Seville",
    "Turin", "Bremen", "Lille", "Malaga", "Verona", "Utrecht",
];
const PEOPLE: [&str; 16] = [
    "Anna", "Marco", "Lucía", "Jonas", "Chloé", "Pietro", "Inés", "Felix", "Nadia", "Tomás", "Greta", "Hugo",
    "Sofia", "Emil", "Clara", "Mateo",
];
const PETS: [&str; 10] = [
    "Biscuit", "Pixel", "Moka", "Rocket", "Nuvola", "Tango", "Pepper", "Kiwi", "Bruno", "Luna",
];
const CARS: [&str; 8] = [
    "Peugeot",
    "Fiat",
    "Seat",
    "Volkswagen",
    "Renault",
    "Skoda",
    "Alfa Romeo",
    "Opel",
];
const COMPANIES: [&str; 10] = [
    "Northwind",
    "Bluefjord",
    "Arcadia Labs",
    "Solenne",
    "Kestrel Systems",
    "Verdant",
    "Orbital Foods",
    "Halcyon Bank",
    "Quillon",
    "Tessera",
];
const SURNAMES: [&str; 10] = [
    "Moreau", "Rossi", "García", "Becker", "Laurent", "Bianchi", "Navarro", "Schulz", "Fontaine", "Romano",
];
const TEAMS: [&str; 8] = [
    "FC Nantes",
    "Torino FC",
    "Real Betis",
    "Werder Bremen",
    "Olympique Lyonnais",
    "Sporting CP",
    "Hellas Verona",
    "FC Utrecht",
];
const RESTAURANTS: [&str; 10] = [
    "La Petite Lune",
    "Trattoria Sole",
    "Casa Lola",
    "Zum Anker",
    "Le Jardin Bleu",
    "Osteria del Ponte",
    "El Faro",
    "Gasthaus Linde",
    "Chez Margot",
    "Il Fico",
];
const HOTELS: [&str; 8] = [
    "Hotel Aurora",
    "Hotel Miramar",
    "Hotel Edelweiss",
    "Hotel Belvedere",
    "Hotel Les Tilleuls",
    "Hotel Alameda",
    "Hotel Seeblick",
    "Hotel Corallo",
];

/// What a slot of a fact template takes its value from.
#[derive(Debug, Clone, Copy)]
enum Slot {
    City,
    Person,
    Pet,
    Car,
    Company,
    Surname,
    Team,
    Restaurant,
}

impl Slot {
    fn values(self) -> &'static [&'static str] {
        match self {
            Slot::City => &CITIES,
            Slot::Person => &PEOPLE,
            Slot::Pet => &PETS,
            Slot::Car => &CARS,
            Slot::Company => &COMPANIES,
            Slot::Surname => &SURNAMES,
            Slot::Team => &TEAMS,
            Slot::Restaurant => &RESTAURANTS,
        }
    }
}

/// A kind of personal fact: statement and question per language (`{v}` is the value, `{p}` a
/// person the fact is about).
struct FactKind {
    key: &'static str,
    slot: Slot,
    /// The fact is about another person (`{p}`), an entity of the graph.
    about_person: bool,
    say: [&'static str; 5],
    ask: [&'static str; 5],
}

const FACTS: [FactKind; 10] = [
    FactKind {
        key: "home_city",
        slot: Slot::City,
        about_person: false,
        say: [
            "I live in {v}.",
            "J'habite à {v}.",
            "Abito a {v}.",
            "Vivo en {v}.",
            "Ich wohne in {v}.",
        ],
        ask: [
            "Which city do I live in?",
            "Dans quelle ville est-ce que j'habite ?",
            "In quale città abito?",
            "¿En qué ciudad vivo?",
            "In welcher Stadt wohne ich?",
        ],
    },
    FactKind {
        key: "sister",
        slot: Slot::Person,
        about_person: false,
        say: [
            "My sister's name is {v}.",
            "Ma sœur s'appelle {v}.",
            "Mia sorella si chiama {v}.",
            "Mi hermana se llama {v}.",
            "Meine Schwester heißt {v}.",
        ],
        ask: [
            "What is my sister's name?",
            "Comment s'appelle ma sœur ?",
            "Come si chiama mia sorella?",
            "¿Cómo se llama mi hermana?",
            "Wie heißt meine Schwester?",
        ],
    },
    FactKind {
        key: "dog",
        slot: Slot::Pet,
        about_person: false,
        say: [
            "My dog is called {v}.",
            "Mon chien s'appelle {v}.",
            "Il mio cane si chiama {v}.",
            "Mi perro se llama {v}.",
            "Mein Hund heißt {v}.",
        ],
        ask: [
            "What is my dog's name?",
            "Comment s'appelle mon chien ?",
            "Come si chiama il mio cane?",
            "¿Cómo se llama mi perro?",
            "Wie heißt mein Hund?",
        ],
    },
    FactKind {
        key: "car",
        slot: Slot::Car,
        about_person: false,
        say: [
            "I drive a {v}.",
            "Je conduis une {v}.",
            "Guido una {v}.",
            "Conduzco un {v}.",
            "Ich fahre einen {v}.",
        ],
        ask: [
            "What car do I drive?",
            "Quelle voiture est-ce que je conduis ?",
            "Che macchina guido?",
            "¿Qué coche conduzco?",
            "Welches Auto fahre ich?",
        ],
    },
    FactKind {
        key: "employer",
        slot: Slot::Company,
        about_person: false,
        say: [
            "I work at {v}.",
            "Je travaille chez {v}.",
            "Lavoro presso {v}.",
            "Trabajo en {v}.",
            "Ich arbeite bei {v}.",
        ],
        ask: [
            "Where do I work?",
            "Où est-ce que je travaille ?",
            "Dove lavoro?",
            "¿Dónde trabajo?",
            "Wo arbeite ich?",
        ],
    },
    FactKind {
        key: "doctor",
        slot: Slot::Surname,
        about_person: false,
        say: [
            "My doctor is Dr {v}.",
            "Mon médecin est le docteur {v}.",
            "Il mio medico è il dottor {v}.",
            "Mi médico es el doctor {v}.",
            "Mein Arzt ist Dr. {v}.",
        ],
        ask: [
            "Who is my doctor?",
            "Qui est mon médecin ?",
            "Chi è il mio medico?",
            "¿Quién es mi médico?",
            "Wer ist mein Arzt?",
        ],
    },
    FactKind {
        key: "team",
        slot: Slot::Team,
        about_person: false,
        say: [
            "My favourite football team is {v}.",
            "Mon équipe de football préférée est {v}.",
            "La mia squadra di calcio preferita è {v}.",
            "Mi equipo de fútbol favorito es {v}.",
            "Meine Lieblingsfußballmannschaft ist {v}.",
        ],
        ask: [
            "Which football team do I support?",
            "Quelle équipe de football est-ce que je soutiens ?",
            "Per quale squadra di calcio tifo?",
            "¿De qué equipo de fútbol soy?",
            "Welche Fußballmannschaft unterstütze ich?",
        ],
    },
    FactKind {
        key: "restaurant",
        slot: Slot::Restaurant,
        about_person: false,
        say: [
            "My favourite restaurant is {v}.",
            "Mon restaurant préféré est {v}.",
            "Il mio ristorante preferito è {v}.",
            "Mi restaurante favorito es {v}.",
            "Mein Lieblingsrestaurant ist {v}.",
        ],
        ask: [
            "What is my favourite restaurant?",
            "Quel est mon restaurant préféré ?",
            "Qual è il mio ristorante preferito?",
            "¿Cuál es mi restaurante favorito?",
            "Was ist mein Lieblingsrestaurant?",
        ],
    },
    FactKind {
        key: "friend_city",
        slot: Slot::City,
        about_person: true,
        say: [
            "{p} lives in {v}.",
            "{p} habite à {v}.",
            "{p} abita a {v}.",
            "{p} vive en {v}.",
            "{p} wohnt in {v}.",
        ],
        ask: [
            "Where does {p} live?",
            "Où habite {p} ?",
            "Dove abita {p}?",
            "¿Dónde vive {p}?",
            "Wo wohnt {p}?",
        ],
    },
    FactKind {
        key: "friend_employer",
        slot: Slot::Company,
        about_person: true,
        say: [
            "{p} works at {v}.",
            "{p} travaille chez {v}.",
            "{p} lavora presso {v}.",
            "{p} trabaja en {v}.",
            "{p} arbeitet bei {v}.",
        ],
        ask: [
            "Where does {p} work?",
            "Où travaille {p} ?",
            "Dove lavora {p}?",
            "¿Dónde trabaja {p}?",
            "Wo arbeitet {p}?",
        ],
    },
];

/// Distractors: same names and places, unrelated statements.
const NOISE: [(Slot, [&str; 5]); 4] = [
    (
        Slot::City,
        [
            "I watched a documentary about {v}.",
            "J'ai regardé un documentaire sur {v}.",
            "Ho guardato un documentario su {v}.",
            "Vi un documental sobre {v}.",
            "Ich habe eine Dokumentation über {v} gesehen.",
        ],
    ),
    (
        Slot::Person,
        [
            "{v} recommended a book to me.",
            "{v} m'a recommandé un livre.",
            "{v} mi ha consigliato un libro.",
            "{v} me recomendó un libro.",
            "{v} hat mir ein Buch empfohlen.",
        ],
    ),
    (
        Slot::Company,
        [
            "I bought new shoes at {v}.",
            "J'ai acheté de nouvelles chaussures chez {v}.",
            "Ho comprato scarpe nuove da {v}.",
            "Compré zapatos nuevos en {v}.",
            "Ich habe neue Schuhe bei {v} gekauft.",
        ],
    ),
    (
        Slot::Restaurant,
        [
            "{v} was closed last Sunday.",
            "{v} était fermé dimanche dernier.",
            "{v} era chiuso domenica scorsa.",
            "{v} estaba cerrado el domingo pasado.",
            "{v} war letzten Sonntag geschlossen.",
        ],
    ),
];

/// Trip notes: title, then (heading, body) with `{hotel}`, `{flight}`, `{restaurant}`.
const TRIP: [(&str, [(&str, &str); 3]); 5] = [
    (
        "Trip notes",
        [
            (
                "Hotel",
                "We are staying at {hotel}, a ten minute walk from the station. Check-in opens at three in the afternoon.",
            ),
            (
                "Flight",
                "The outbound flight is {flight}. It leaves at 9:40 in the morning; arrive at the airport two hours early.",
            ),
            (
                "Dinner",
                "A table is booked at {restaurant} on the first evening, at eight o'clock.",
            ),
        ],
    ),
    (
        "Notes de voyage",
        [
            (
                "Hôtel",
                "Nous logeons à l'{hotel}, à dix minutes à pied de la gare. L'enregistrement ouvre à quinze heures.",
            ),
            (
                "Vol",
                "Le vol aller est le {flight}. Il part à 9 h 40 ; il faut arriver à l'aéroport deux heures avant.",
            ),
            (
                "Dîner",
                "Une table est réservée chez {restaurant} le premier soir, à vingt heures.",
            ),
        ],
    ),
    (
        "Note di viaggio",
        [
            (
                "Albergo",
                "Alloggiamo all'{hotel}, a dieci minuti a piedi dalla stazione. Il check-in apre alle tre del pomeriggio.",
            ),
            (
                "Volo",
                "Il volo di andata è il {flight}. Parte alle 9:40; bisogna arrivare in aeroporto due ore prima.",
            ),
            (
                "Cena",
                "Abbiamo prenotato un tavolo da {restaurant} la prima sera, alle otto.",
            ),
        ],
    ),
    (
        "Notas del viaje",
        [
            (
                "Hotel",
                "Nos alojamos en el {hotel}, a diez minutos a pie de la estación. El registro abre a las tres de la tarde.",
            ),
            (
                "Vuelo",
                "El vuelo de ida es el {flight}. Sale a las 9:40; hay que llegar al aeropuerto dos horas antes.",
            ),
            (
                "Cena",
                "Hay una mesa reservada en {restaurant} la primera noche, a las ocho.",
            ),
        ],
    ),
    (
        "Reisenotizen",
        [
            (
                "Hotel",
                "Wir übernachten im {hotel}, zehn Minuten zu Fuß vom Bahnhof. Der Check-in beginnt um drei Uhr nachmittags.",
            ),
            (
                "Flug",
                "Der Hinflug ist {flight}. Er startet um 9:40 Uhr; wir sollten zwei Stunden vorher am Flughafen sein.",
            ),
            (
                "Abendessen",
                "Am ersten Abend ist um acht Uhr ein Tisch im {restaurant} reserviert.",
            ),
        ],
    ),
];

/// Questions on the trip notes, per section, per language.
const TRIP_ASK: [[&str; 5]; 3] = [
    [
        "Which hotel are we staying at on the trip?",
        "Dans quel hôtel logeons-nous pendant le voyage ?",
        "In quale albergo alloggiamo durante il viaggio?",
        "¿En qué hotel nos alojamos durante el viaje?",
        "In welchem Hotel übernachten wir auf der Reise?",
    ],
    [
        "What is the flight number for the trip?",
        "Quel est le numéro du vol pour le voyage ?",
        "Qual è il numero del volo per il viaggio?",
        "¿Cuál es el número de vuelo del viaje?",
        "Wie lautet die Flugnummer für die Reise?",
    ],
    [
        "Where is dinner booked on the first evening?",
        "Où le dîner est-il réservé le premier soir ?",
        "Dove è prenotata la cena la prima sera?",
        "¿Dónde está reservada la cena la primera noche?",
        "Wo ist das Abendessen am ersten Abend reserviert?",
    ],
];

/// A distractor document per language (same structure, unrelated content).
const GARDEN: [(&str, [(&str, &str); 2]); 5] = [
    (
        "Garden notes",
        [
            (
                "Tomatoes",
                "Plant the tomatoes along the south fence in April and water them every evening.",
            ),
            (
                "Roses",
                "Prune the roses in February, just above an outward-facing bud.",
            ),
        ],
    ),
    (
        "Notes de jardin",
        [
            (
                "Tomates",
                "Planter les tomates le long de la clôture sud en avril et les arroser chaque soir.",
            ),
            (
                "Rosiers",
                "Tailler les rosiers en février, juste au-dessus d'un bourgeon tourné vers l'extérieur.",
            ),
        ],
    ),
    (
        "Appunti sull'orto",
        [
            (
                "Pomodori",
                "Piantare i pomodori lungo la recinzione sud ad aprile e annaffiarli ogni sera.",
            ),
            (
                "Rose",
                "Potare le rose a febbraio, appena sopra una gemma rivolta verso l'esterno.",
            ),
        ],
    ),
    (
        "Notas del jardín",
        [
            (
                "Tomates",
                "Plantar los tomates junto a la valla sur en abril y regarlos cada tarde.",
            ),
            (
                "Rosas",
                "Podar las rosas en febrero, justo encima de una yema orientada hacia fuera.",
            ),
        ],
    ),
    (
        "Gartennotizen",
        [
            (
                "Tomaten",
                "Die Tomaten im April am Südzaun pflanzen und jeden Abend gießen.",
            ),
            (
                "Rosen",
                "Die Rosen im Februar schneiden, knapp über einer nach außen zeigenden Knospe.",
            ),
        ],
    ),
];

/// Conversation topics for the router: messages per language. The last three are close to the
/// first three (another room to renovate, another endurance sport, another file for the bank),
/// sharing words and situations with them: the hard cases of routing.
const TOPICS: [(&str, [[&str; 4]; 5]); 6] = [
    (
        "kitchen_renovation",
        [
            [
                "We should renovate the kitchen this spring.",
                "Which tiles would suit a small kitchen with little light?",
                "The plumber can move the sink under the window.",
                "Let's keep the old oven and replace the worktop.",
            ],
            [
                "Il faudrait rénover la cuisine ce printemps.",
                "Quel carrelage irait dans une petite cuisine peu lumineuse ?",
                "Le plombier peut déplacer l'évier sous la fenêtre.",
                "Gardons l'ancien four et remplaçons le plan de travail.",
            ],
            [
                "Dovremmo ristrutturare la cucina questa primavera.",
                "Quali piastrelle starebbero bene in una cucina piccola e poco luminosa?",
                "L'idraulico può spostare il lavello sotto la finestra.",
                "Teniamo il vecchio forno e sostituiamo il piano di lavoro.",
            ],
            [
                "Deberíamos reformar la cocina esta primavera.",
                "¿Qué azulejos quedarían bien en una cocina pequeña con poca luz?",
                "El fontanero puede mover el fregadero bajo la ventana.",
                "Mantengamos el horno viejo y cambiemos la encimera.",
            ],
            [
                "Wir sollten die Küche diesen Frühling renovieren.",
                "Welche Fliesen passen in eine kleine, dunkle Küche?",
                "Der Klempner kann die Spüle unter das Fenster versetzen.",
                "Behalten wir den alten Ofen und ersetzen die Arbeitsplatte.",
            ],
        ],
    ),
    (
        "marathon_training",
        [
            [
                "I signed up for a marathon in October.",
                "How many long runs per week should my training plan have?",
                "My knee hurt after yesterday's twenty kilometre run.",
                "Which running shoes are good for long distances?",
            ],
            [
                "Je me suis inscrit à un marathon en octobre.",
                "Combien de sorties longues par semaine dans mon plan d'entraînement ?",
                "J'ai eu mal au genou après la course de vingt kilomètres d'hier.",
                "Quelles chaussures de course conviennent aux longues distances ?",
            ],
            [
                "Mi sono iscritto a una maratona a ottobre.",
                "Quante corse lunghe a settimana dovrebbe avere il mio piano di allenamento?",
                "Mi faceva male il ginocchio dopo la corsa di venti chilometri di ieri.",
                "Quali scarpe da corsa vanno bene per le lunghe distanze?",
            ],
            [
                "Me he apuntado a un maratón en octubre.",
                "¿Cuántas tiradas largas por semana debería tener mi plan de entrenamiento?",
                "Me dolió la rodilla después de la carrera de veinte kilómetros de ayer.",
                "¿Qué zapatillas de correr van bien para largas distancias?",
            ],
            [
                "Ich habe mich für einen Marathon im Oktober angemeldet.",
                "Wie viele lange Läufe pro Woche sollte mein Trainingsplan haben?",
                "Nach dem Zwanzig-Kilometer-Lauf gestern tat mir das Knie weh.",
                "Welche Laufschuhe eignen sich für lange Strecken?",
            ],
        ],
    ),
    (
        "tax_return",
        [
            [
                "I need to file my tax return before the end of May.",
                "Can I deduct the cost of my home office?",
                "Where did I put last year's tax assessment?",
                "The accountant asked for the bank statements for December.",
            ],
            [
                "Je dois faire ma déclaration d'impôts avant fin mai.",
                "Est-ce que je peux déduire les frais de mon bureau à domicile ?",
                "Où ai-je rangé l'avis d'imposition de l'an dernier ?",
                "Le comptable a demandé les relevés bancaires de décembre.",
            ],
            [
                "Devo presentare la dichiarazione dei redditi entro la fine di maggio.",
                "Posso detrarre le spese del mio ufficio in casa?",
                "Dove ho messo l'avviso fiscale dell'anno scorso?",
                "Il commercialista ha chiesto gli estratti conto di dicembre.",
            ],
            [
                "Tengo que presentar la declaración de la renta antes de finales de mayo.",
                "¿Puedo deducir los gastos de mi despacho en casa?",
                "¿Dónde guardé la liquidación de impuestos del año pasado?",
                "El gestor pidió los extractos bancarios de diciembre.",
            ],
            [
                "Ich muss meine Steuererklärung bis Ende Mai abgeben.",
                "Kann ich die Kosten für mein Arbeitszimmer absetzen?",
                "Wo habe ich den Steuerbescheid vom letzten Jahr hingelegt?",
                "Der Steuerberater hat die Kontoauszüge für Dezember angefordert.",
            ],
        ],
    ),
    (
        "bathroom_renovation",
        [
            [
                "The bathroom needs renovating too, the shower leaks.",
                "Should we put a walk-in shower instead of the bathtub?",
                "The bathroom tiles are cracked around the mirror.",
                "We need a ventilation fan in the bathroom.",
            ],
            [
                "La salle de bain aussi a besoin de travaux, la douche fuit.",
                "On met une douche à l'italienne à la place de la baignoire ?",
                "Le carrelage de la salle de bain est fissuré autour du miroir.",
                "Il nous faut une ventilation dans la salle de bain.",
            ],
            [
                "Anche il bagno va ristrutturato, la doccia perde.",
                "Mettiamo una doccia a filo pavimento al posto della vasca?",
                "Le piastrelle del bagno sono crepate intorno allo specchio.",
                "Ci serve un aspiratore nel bagno.",
            ],
            [
                "El baño también necesita una reforma, la ducha gotea.",
                "¿Ponemos un plato de ducha en lugar de la bañera?",
                "Los azulejos del baño están agrietados alrededor del espejo.",
                "Necesitamos un extractor en el baño.",
            ],
            [
                "Das Bad muss auch renoviert werden, die Dusche ist undicht.",
                "Sollen wir statt der Badewanne eine bodengleiche Dusche einbauen?",
                "Die Fliesen im Bad haben Risse um den Spiegel.",
                "Wir brauchen einen Lüfter im Bad.",
            ],
        ],
    ),
    (
        "cycling_race",
        [
            [
                "I want to ride a hundred kilometre cycling race in June.",
                "How many hours on the bike per week should my training plan have?",
                "My knee hurts after climbing hills on the bike.",
                "Which bike saddle is comfortable for long rides?",
            ],
            [
                "Je veux faire une course cycliste de cent kilomètres en juin.",
                "Combien d'heures de vélo par semaine dans mon plan d'entraînement ?",
                "J'ai mal au genou après les montées à vélo.",
                "Quelle selle de vélo est confortable pour les longues sorties ?",
            ],
            [
                "Voglio fare una gara ciclistica di cento chilometri a giugno.",
                "Quante ore in bici a settimana dovrebbe avere il mio piano di allenamento?",
                "Mi fa male il ginocchio dopo le salite in bici.",
                "Quale sella da bici è comoda per le uscite lunghe?",
            ],
            [
                "Quiero hacer una carrera ciclista de cien kilómetros en junio.",
                "¿Cuántas horas de bici por semana debería tener mi plan de entrenamiento?",
                "Me duele la rodilla después de las subidas en bici.",
                "¿Qué sillín de bici es cómodo para salidas largas?",
            ],
            [
                "Ich möchte im Juni ein Radrennen über hundert Kilometer fahren.",
                "Wie viele Stunden auf dem Rad pro Woche sollte mein Trainingsplan haben?",
                "Nach den Anstiegen mit dem Rad tut mir das Knie weh.",
                "Welcher Fahrradsattel ist für lange Touren bequem?",
            ],
        ],
    ),
    (
        "home_loan",
        [
            [
                "We are applying for a mortgage to buy the flat.",
                "The bank wants three months of payslips for the loan.",
                "Is a fixed rate better than a variable rate for the mortgage?",
                "The notary needs the loan offer before the signing.",
            ],
            [
                "On fait une demande de prêt immobilier pour acheter l'appartement.",
                "La banque veut trois mois de fiches de paie pour le prêt.",
                "Un taux fixe vaut-il mieux qu'un taux variable pour le crédit immobilier ?",
                "Le notaire a besoin de l'offre de prêt avant la signature.",
            ],
            [
                "Stiamo chiedendo un mutuo per comprare l'appartamento.",
                "La banca vuole tre buste paga per il mutuo.",
                "Per il mutuo è meglio un tasso fisso o variabile?",
                "Il notaio ha bisogno dell'offerta di mutuo prima del rogito.",
            ],
            [
                "Estamos pidiendo una hipoteca para comprar el piso.",
                "El banco quiere tres nóminas para el préstamo.",
                "¿Es mejor un tipo fijo que uno variable para la hipoteca?",
                "El notario necesita la oferta del préstamo antes de la firma.",
            ],
            [
                "Wir beantragen einen Kredit für den Kauf der Wohnung.",
                "Die Bank will drei Gehaltsabrechnungen für das Darlehen.",
                "Ist ein fester Zinssatz besser als ein variabler für die Baufinanzierung?",
                "Der Notar braucht das Kreditangebot vor der Unterzeichnung.",
            ],
        ],
    ),
];

fn lang_index(lang: &str) -> usize {
    LANGS.iter().position(|l| *l == lang).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
pub struct Fact {
    pub key: String,
    pub lang: String,
    pub text: String,
    /// The value the answer must contain (a name, a city...).
    pub value: String,
    /// The person the fact is about, if any (a graph entity).
    pub about: Option<String>,
}

/// What a question expects.
#[derive(Debug, Clone, Serialize)]
pub enum Gold {
    /// The memory created for this fact (index in [`UserCorpus::facts`]).
    Fact(usize),
    /// A passage of the trip notes containing this text.
    Passage(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct Question {
    pub text: String,
    pub lang: String,
    /// Asked in another language than the fact or document.
    pub cross_lingual: bool,
    pub gold: Gold,
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub file_name: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub text: String,
    /// The topic the message belongs to (ground truth for the router).
    pub topic: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserCorpus {
    pub lang: String,
    pub facts: Vec<Fact>,
    pub noise: Vec<String>,
    pub documents: Vec<Document>,
    pub questions: Vec<Question>,
    pub conversation: Vec<Turn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Corpus {
    pub seed: u64,
    pub users: Vec<UserCorpus>,
}

/// Parameters of the corpus.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub seed: u64,
    pub users: usize,
    /// Personal facts per user (at most the number of fact kinds).
    pub facts_per_user: usize,
    pub noise_per_user: usize,
    /// Topics of each conversation: 3 distinct ones, up to 6 with the three close to them.
    pub topics: usize,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            seed: 7,
            users: 5,
            facts_per_user: 8,
            noise_per_user: 12,
            topics: 3,
        }
    }
}

fn fill(template: &str, v: &str, p: Option<&str>) -> String {
    let s = template.replace("{v}", v);
    match p {
        Some(p) => s.replace("{p}", p),
        None => s,
    }
}

/// Generates the corpus for `spec`. Same spec, same corpus.
pub fn generate(spec: Spec) -> Corpus {
    let mut rng = Rng::new(spec.seed);
    let users = (0..spec.users)
        .map(|u| user(&mut rng, LANGS[u % LANGS.len()], spec))
        .collect();
    Corpus {
        seed: spec.seed,
        users,
    }
}

fn user(rng: &mut Rng, lang: &str, spec: Spec) -> UserCorpus {
    let li = lang_index(lang);
    let other = LANGS[(li + 1 + rng.below(LANGS.len() - 1)) % LANGS.len()];
    let oi = lang_index(other);

    let mut kinds: Vec<usize> = (0..FACTS.len()).collect();
    rng.shuffle(&mut kinds);
    kinds.truncate(spec.facts_per_user.min(FACTS.len()));

    let mut facts = Vec::new();
    let mut questions = Vec::new();
    for k in kinds {
        let kind = &FACTS[k];
        let value = *rng.pick(kind.slot.values());
        let person = kind.about_person.then(|| *rng.pick(&PEOPLE));
        // Most facts are told in the user's language, some in another one.
        let said_in = if rng.below(5) == 0 { oi } else { li };
        facts.push(Fact {
            key: kind.key.into(),
            lang: LANGS[said_in].into(),
            text: fill(kind.say[said_in], value, person),
            value: value.into(),
            about: person.map(str::to_string),
        });
        let i = facts.len() - 1;
        for (qi, cross) in [(li, said_in != li), (oi, said_in != oi)] {
            questions.push(Question {
                text: fill(kind.ask[qi], value, person),
                lang: LANGS[qi].into(),
                cross_lingual: cross,
                gold: Gold::Fact(i),
            });
        }
    }

    let noise = (0..spec.noise_per_user)
        .map(|_| {
            let (slot, t) = rng.pick(&NOISE);
            fill(t[li], rng.pick(slot.values()), None)
        })
        .collect();

    let hotel = *rng.pick(&HOTELS);
    let flight = format!(
        "{}{} {}",
        (b'A' + rng.below(26) as u8) as char,
        (b'A' + rng.below(26) as u8) as char,
        1000 + rng.below(9000)
    );
    let restaurant = *rng.pick(&RESTAURANTS);
    let (title, sections) = TRIP[li];
    let mut trip = format!("# {title}\n");
    for (heading, body) in sections {
        let body = body
            .replace("{hotel}", hotel)
            .replace("{flight}", &flight)
            .replace("{restaurant}", restaurant);
        trip.push_str(&format!("\n## {heading}\n\n{body}\n"));
    }
    let (gtitle, gsections) = GARDEN[li];
    let mut garden = format!("# {gtitle}\n");
    for (heading, body) in gsections {
        garden.push_str(&format!("\n## {heading}\n\n{body}\n"));
    }
    for (section, value) in [hotel.to_string(), flight.clone(), restaurant.to_string()]
        .into_iter()
        .enumerate()
    {
        for (qi, cross) in [(li, false), (oi, true)] {
            questions.push(Question {
                text: TRIP_ASK[section][qi].into(),
                lang: LANGS[qi].into(),
                cross_lingual: cross,
                gold: Gold::Passage(value.clone()),
            });
        }
    }

    // Blocks of two or three messages per topic, revisiting topics.
    let topics = spec.topics.clamp(2, TOPICS.len());
    let mut conversation = Vec::new();
    let mut next = vec![0usize; topics];
    let mut topic = rng.below(topics);
    while next.iter().any(|n| *n < 4) {
        if next[topic] < 4 {
            let block = 2 + rng.below(2);
            for _ in 0..block {
                if next[topic] >= 4 {
                    break;
                }
                let (name, msgs) = TOPICS[topic];
                conversation.push(Turn {
                    text: msgs[li][next[topic]].into(),
                    topic: name.into(),
                });
                next[topic] += 1;
            }
        }
        topic = (topic + 1 + rng.below(topics - 1)) % topics;
    }

    UserCorpus {
        lang: lang.into(),
        facts,
        noise,
        documents: vec![
            Document {
                file_name: "trip.md".into(),
                markdown: trip,
            },
            Document {
                file_name: "garden.md".into(),
                markdown: garden,
            },
        ],
        questions,
        conversation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_corpus() {
        let a = generate(Spec::default());
        let b = generate(Spec::default());
        assert_eq!(
            serde_json::to_string(&a).unwrap_or_default(),
            serde_json::to_string(&b).unwrap_or_default()
        );
        let c = generate(Spec {
            seed: 8,
            ..Spec::default()
        });
        assert_ne!(
            serde_json::to_string(&a).unwrap_or_default(),
            serde_json::to_string(&c).unwrap_or_default()
        );
    }

    #[test]
    fn close_topics_double_the_conversation_and_keep_the_first_ones() {
        let usual = generate(Spec::default());
        let close = generate(Spec {
            topics: 6,
            ..Spec::default()
        });
        for (u, c) in usual.users.iter().zip(&close.users) {
            assert_eq!(c.conversation.len(), 24);
            let mut names: Vec<&str> = c.conversation.iter().map(|t| t.topic.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), 6);
            assert_eq!(u.facts.len(), c.facts.len());
        }
    }

    #[test]
    fn every_user_has_facts_questions_documents_and_a_full_conversation() {
        let corpus = generate(Spec::default());
        assert_eq!(corpus.users.len(), 5);
        let langs: Vec<&str> = corpus.users.iter().map(|u| u.lang.as_str()).collect();
        assert_eq!(langs, LANGS);
        for u in &corpus.users {
            assert_eq!(u.facts.len(), 8);
            assert_eq!(u.questions.len(), 8 * 2 + 3 * 2);
            assert!(u.questions.iter().any(|q| q.cross_lingual));
            assert_eq!(u.conversation.len(), 12);
            assert!(u.documents[0].markdown.contains("## "));
            for f in &u.facts {
                assert!(f.text.contains(&f.value), "{f:?}");
                assert!(!f.text.contains('{'), "{f:?}");
            }
            for q in &u.questions {
                assert!(!q.text.contains('{'), "{q:?}");
            }
        }
    }
}
