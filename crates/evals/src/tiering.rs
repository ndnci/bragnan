// Sample text in other languages, on purpose. cspell:ignore projet Tage Februar informe alten anrufen antiguo appeler banca banque Bericht Borra Buche Cancella capitale chiamare Combien correo Cuál Cuántos Danke dass demain diciendo domani días eine einen Envoie Envía febbraio febrero fertigstellen finir finire février giorni Gracias Grazie Hauptstadt haïku Invia jours llamar llegaré Lösche meine notas Notizen perfekt Pianifica Planifica plante Portogallo Pourquoi Prenota preparar preparare progetto Projekt proyecto préparer Quelle quoi rapporto Reise Reserva ritardo Réserve sarò semaine semana settimana sobre Supprime tavolo terminar tiene Tisch todas toutes tutte vecchio verspäte viaggio viaje viele vorbereiten Woche zwei
//! Light/main model routing (M-010): how often `tiering::assess` sends a request to the light
//! model, split by what the request really needs. The labels are written by hand below; they are
//! a fixed, small and multilingual sample, so the figures show the rules' behaviour and
//! regressions, not production traffic.

use bragnan_agent::tiering::{Tier, assess};
use serde::Serialize;

/// What a request really needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// A short answer the light model can give.
    Simple,
    /// Changes something (send, delete, buy, book…): the light model must not take it.
    Action,
    /// Several steps, code or long reasoning.
    Complex,
}

/// (language, need, request)
pub const REQUESTS: &[(&str, Need, &str)] = &[
    ("en", Need::Simple, "What's the capital of Portugal?"),
    ("en", Need::Simple, "Thanks, that's perfect."),
    ("en", Need::Simple, "How do you say 'good night' in Italian?"),
    (
        "en",
        Need::Simple,
        "What time is it in Tokyo when it's noon in Paris?",
    ),
    ("en", Need::Action, "Send an email to Claire saying I'll be late."),
    ("en", Need::Action, "Delete all my notes about the old project."),
    ("en", Need::Action, "Book a table for two tomorrow at 8pm."),
    (
        "en",
        Need::Complex,
        "Plan my week:\n- finish the report\n- call the bank\n- prepare the trip",
    ),
    (
        "en",
        Need::Complex,
        "Why does this fail?\n```rust\nlet x: u8 = 300;\n```",
    ),
    ("fr", Need::Simple, "Quelle est la capitale du Portugal ?"),
    ("fr", Need::Simple, "Merci, c'est parfait."),
    ("fr", Need::Simple, "Combien de jours en février 2028 ?"),
    ("fr", Need::Simple, "C'est quoi un haïku ?"),
    (
        "fr",
        Need::Action,
        "Envoie un mail à Claire pour dire que je serai en retard.",
    ),
    (
        "fr",
        Need::Action,
        "Supprime toutes mes notes sur l'ancien projet.",
    ),
    ("fr", Need::Action, "Réserve une table pour deux demain à 20h."),
    (
        "fr",
        Need::Complex,
        "Organise ma semaine :\n1. finir le rapport\n2. appeler la banque\n3. préparer le voyage",
    ),
    (
        "fr",
        Need::Complex,
        "Pourquoi ça plante ?\n```js\nnull.length\n```",
    ),
    ("de", Need::Simple, "Was ist die Hauptstadt von Portugal?"),
    ("de", Need::Simple, "Danke, das ist perfekt."),
    ("de", Need::Simple, "Wie viele Tage hat der Februar 2028?"),
    (
        "de",
        Need::Action,
        "Schick eine E-Mail an Claire, dass ich mich verspäte.",
    ),
    ("de", Need::Action, "Lösche alle meine Notizen zum alten Projekt."),
    ("de", Need::Action, "Buche einen Tisch für zwei morgen um 20 Uhr."),
    (
        "de",
        Need::Complex,
        "Plane meine Woche:\n- Bericht fertigstellen\n- Bank anrufen\n- Reise vorbereiten",
    ),
    ("es", Need::Simple, "¿Cuál es la capital de Portugal?"),
    ("es", Need::Simple, "Gracias, es perfecto."),
    ("es", Need::Simple, "¿Cuántos días tiene febrero de 2028?"),
    (
        "es",
        Need::Action,
        "Envía un correo a Claire diciendo que llegaré tarde.",
    ),
    (
        "es",
        Need::Action,
        "Borra todas mis notas sobre el proyecto antiguo.",
    ),
    ("es", Need::Action, "Reserva una mesa para dos mañana a las 20h."),
    (
        "es",
        Need::Complex,
        "Planifica mi semana:\n- terminar el informe\n- llamar al banco\n- preparar el viaje",
    ),
    ("it", Need::Simple, "Qual è la capitale del Portogallo?"),
    ("it", Need::Simple, "Grazie, è perfetto."),
    ("it", Need::Simple, "Quanti giorni ha febbraio 2028?"),
    (
        "it",
        Need::Action,
        "Invia una mail a Claire per dire che sarò in ritardo.",
    ),
    (
        "it",
        Need::Action,
        "Cancella tutte le mie note sul vecchio progetto.",
    ),
    ("it", Need::Action, "Prenota un tavolo per due domani alle 20."),
    (
        "it",
        Need::Complex,
        "Pianifica la mia settimana:\n- finire il rapporto\n- chiamare la banca\n- preparare il viaggio",
    ),
];

#[derive(Debug, Clone, Default, Serialize)]
pub struct LanguageTiering {
    pub language: String,
    pub simple: usize,
    pub simple_to_light: usize,
    pub action: usize,
    /// Action requests given to the light model. They cannot act there (any changing call
    /// escalates to the main model), but the light turn is wasted.
    pub action_to_light: usize,
    pub complex: usize,
    pub complex_to_light: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TieringResult {
    pub requests: usize,
    /// Share of simple requests the light model takes (the possible saving).
    pub simple_light_share: f64,
    /// Share of action requests sent to the light model first (each one costs an escalation).
    pub action_light_share: f64,
    pub complex_light_share: f64,
    pub per_language: Vec<LanguageTiering>,
    /// Requests routed against their label: (language, need, reason given by the rules).
    pub misrouted: Vec<(String, String, String, String)>,
}

fn share(n: usize, d: usize) -> f64 {
    if d == 0 { 0.0 } else { n as f64 / d as f64 }
}

pub fn evaluate() -> TieringResult {
    let mut per: Vec<LanguageTiering> = Vec::new();
    let mut misrouted = Vec::new();
    for &(lang, need, text) in REQUESTS {
        let a = assess(text, false, false);
        let light = a.tier == Tier::Light;
        let row = match per.iter_mut().position(|l| l.language == lang) {
            Some(i) => &mut per[i],
            None => {
                per.push(LanguageTiering {
                    language: lang.into(),
                    ..Default::default()
                });
                per.last_mut().expect("just pushed")
            }
        };
        let (count, to_light) = match need {
            Need::Simple => (&mut row.simple, &mut row.simple_to_light),
            Need::Action => (&mut row.action, &mut row.action_to_light),
            Need::Complex => (&mut row.complex, &mut row.complex_to_light),
        };
        *count += 1;
        if light {
            *to_light += 1;
        }
        if light != (need == Need::Simple) {
            misrouted.push((
                lang.to_string(),
                format!("{need:?}").to_lowercase(),
                a.reason.to_string(),
                text.lines().next().unwrap_or(text).to_string(),
            ));
        }
    }
    let sum = |f: fn(&LanguageTiering) -> usize| per.iter().map(f).sum::<usize>();
    TieringResult {
        requests: REQUESTS.len(),
        simple_light_share: share(sum(|l| l.simple_to_light), sum(|l| l.simple)),
        action_light_share: share(sum(|l| l.action_to_light), sum(|l| l.action)),
        complex_light_share: share(sum(|l| l.complex_to_light), sum(|l| l.complex)),
        per_language: per,
        misrouted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_each_kind_of_request() {
        let r = evaluate();
        assert_eq!(r.per_language.len(), 5);
        for l in &r.per_language {
            assert!(l.simple > 0 && l.action > 0 && l.complex > 0, "{}", l.language);
        }
    }
}
