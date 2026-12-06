//! The few texts the server writes itself (emails, birthday reminders, the test notification), in
//! the five interface languages. Everything else is localized by the clients.

pub struct Texts {
    /// `{url}`
    pub open_link: &'static str,
    pub email_footer: &'static str,
    /// `{n}`
    pub digest_subject: &'static str,
    pub digest_intro: &'static str,
    /// `{name}`
    pub birthday_today: &'static str,
    /// `{name}`
    pub birthday_soon: &'static str,
    /// `{name}`, `{age}`
    pub birthday_age: &'static str,
    pub test_title: &'static str,
    pub test_body: &'static str,
    /// `{version}`
    pub update_title: &'static str,
    pub update_body: &'static str,
}

static EN: Texts = Texts {
    open_link: "Open Bragnan: {url}",
    email_footer: "You receive this email because email notifications are on. Change it in Settings, Notifications.",
    digest_subject: "Bragnan: {n} notifications",
    digest_intro: "Here is what happened since your last digest:",
    birthday_today: "{name}'s birthday is today",
    birthday_soon: "{name}'s birthday is in a week",
    birthday_age: "{name} turns {age}.",
    test_title: "Test notification",
    test_body: "Notifications reach you here.",
    update_title: "Bragnan {version} is available",
    update_body: "Read what is new in Administration, Updates. Nothing is installed until you update.",
};

static FR: Texts = Texts {
    open_link: "Ouvrir Bragnan : {url}",
    email_footer: "Vous recevez cet e-mail parce que les notifications par e-mail sont activées. Modifiez-les dans Réglages, Notifications.",
    digest_subject: "Bragnan : {n} notifications",
    digest_intro: "Voici ce qui s'est passé depuis votre dernier résumé :",
    birthday_today: "C'est l'anniversaire de {name} aujourd'hui",
    birthday_soon: "L'anniversaire de {name} est dans une semaine",
    birthday_age: "{name} fête ses {age} ans.",
    test_title: "Notification de test",
    test_body: "Les notifications vous parviennent ici.",
    update_title: "Bragnan {version} est disponible",
    update_body: "Découvrez les nouveautés dans Administration, Mises à jour. Rien n'est installé tant que vous ne mettez pas à jour.",
};

static DE: Texts = Texts {
    open_link: "Bragnan öffnen: {url}",
    email_footer: "Sie erhalten diese E-Mail, weil E-Mail-Benachrichtigungen aktiviert sind. Ändern Sie das unter Einstellungen, Benachrichtigungen.",
    digest_subject: "Bragnan: {n} Benachrichtigungen",
    digest_intro: "Das ist seit Ihrer letzten Zusammenfassung passiert:",
    birthday_today: "{name} hat heute Geburtstag",
    birthday_soon: "{name} hat in einer Woche Geburtstag",
    birthday_age: "{name} wird {age}.",
    test_title: "Testbenachrichtigung",
    test_body: "Benachrichtigungen erreichen Sie hier.",
    update_title: "Bragnan {version} ist verfügbar",
    update_body: "Lesen Sie die Neuerungen unter Administration, Updates. Nichts wird installiert, bevor Sie aktualisieren.",
};

static ES: Texts = Texts {
    open_link: "Abrir Bragnan: {url}",
    email_footer: "Recibes este correo porque las notificaciones por correo están activadas. Cámbialo en Ajustes, Notificaciones.",
    digest_subject: "Bragnan: {n} notificaciones",
    digest_intro: "Esto es lo que ha pasado desde tu último resumen:",
    birthday_today: "Hoy es el cumpleaños de {name}",
    birthday_soon: "El cumpleaños de {name} es dentro de una semana",
    birthday_age: "{name} cumple {age} años.",
    test_title: "Notificación de prueba",
    test_body: "Las notificaciones te llegan aquí.",
    update_title: "Bragnan {version} está disponible",
    update_body: "Consulta las novedades en Administración, Actualizaciones. No se instala nada hasta que actualices.",
};

static IT: Texts = Texts {
    open_link: "Apri Bragnan: {url}",
    email_footer: "Ricevi questa email perché le notifiche via email sono attive. Puoi cambiarlo in Impostazioni, Notifiche.",
    digest_subject: "Bragnan: {n} notifiche",
    digest_intro: "Ecco cosa è successo dall'ultimo riepilogo:",
    birthday_today: "Oggi è il compleanno di {name}",
    birthday_soon: "Il compleanno di {name} è tra una settimana",
    birthday_age: "{name} compie {age} anni.",
    test_title: "Notifica di prova",
    test_body: "Le notifiche ti arrivano qui.",
    update_title: "Bragnan {version} è disponibile",
    update_body: "Leggi le novità in Amministrazione, Aggiornamenti. Nulla viene installato finché non aggiorni.",
};

pub fn texts(locale: &str) -> &'static Texts {
    match locale {
        "fr" => &FR,
        "de" => &DE,
        "es" => &ES,
        "it" => &IT,
        _ => &EN,
    }
}

/// Replaces `{key}` placeholders.
pub fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_the_same_placeholders() {
        let all = ["en", "fr", "de", "es", "it"].map(texts);
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(k, _)| k.to_string()))
                .collect();
            v.sort();
            v
        };
        for t in &all[1..] {
            assert_eq!(holes(t.open_link), holes(EN.open_link));
            assert_eq!(holes(t.digest_subject), holes(EN.digest_subject));
            assert_eq!(holes(t.birthday_today), holes(EN.birthday_today));
            assert_eq!(holes(t.birthday_soon), holes(EN.birthday_soon));
            assert_eq!(holes(t.birthday_age), holes(EN.birthday_age));
            assert_eq!(holes(t.update_title), holes(EN.update_title));
        }
        assert_eq!(
            fill(EN.birthday_age, &[("name", "Ada"), ("age", "36")]),
            "Ada turns 36."
        );
        assert!(std::ptr::eq(texts("xx"), &EN));
    }
}
