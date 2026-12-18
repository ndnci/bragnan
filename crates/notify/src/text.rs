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
    /// `{app}`, `{version}`: to reviewers, a submission waits.
    pub submission_title: &'static str,
    pub submission_body: &'static str,
    /// `{app}`, `{version}`: to the submitter.
    pub published_title: &'static str,
    pub published_body: &'static str,
    /// `{app}`, `{version}`: to the submitter; the body is the reviewer's reason.
    pub rejected_title: &'static str,
    /// `{app}`, `{version}`: to the submitter; the body is the reason.
    pub unpublished_title: &'static str,
    /// `{name}`, `{app}`: to administrators, a member asks for an app; the body is their note.
    pub app_request_title: &'static str,
    pub app_request_body: &'static str,
    /// `{app}`: to the members who asked, an administrator installed it.
    pub app_ready_title: &'static str,
    pub app_ready_body: &'static str,
    /// `{app}`: to the member who asked, an administrator declined.
    pub app_declined_title: &'static str,
    /// Pushes to the mobile app carry no content (ADR-0033): this line only.
    pub mobile_title: &'static str,
    pub mobile_body: &'static str,
}

static EN: Texts = Texts {
    open_link: "Open Bragnan: {url}",
    email_footer: "You receive this email because email notifications are on. Change it in My Bragnan, Notifications.",
    digest_subject: "Bragnan: {n} notifications",
    digest_intro: "Here is what happened since your last digest:",
    birthday_today: "{name}'s birthday is today",
    birthday_soon: "{name}'s birthday is in a week",
    birthday_age: "{name} turns {age}.",
    test_title: "Test notification",
    test_body: "Notifications reach you here.",
    update_title: "Bragnan {version} is available",
    update_body: "Read what is new in Administration, Updates. Nothing is installed until you update.",
    submission_title: "{app} {version} waits for review",
    submission_body: "Review it in Apps, Publish: the checks, permissions and files are listed there.",
    published_title: "{app} {version} is published",
    published_body: "Your app is in the registry index. Instances reading this registry can now add it.",
    rejected_title: "{app} {version} was not published",
    unpublished_title: "{app} {version} was removed from the registry",
    app_request_title: "{name} asks for {app}",
    app_request_body: "Install it from Apps: its card shows the request.",
    app_ready_title: "{app} is ready on Bragnan",
    app_ready_body: "Open Apps and turn it on for yourself.",
    app_declined_title: "{app} will not be installed for now",
    mobile_title: "Bragnan",
    mobile_body: "You have a new notification.",
};

static FR: Texts = Texts {
    open_link: "Ouvrir Bragnan : {url}",
    email_footer: "Vous recevez cet e-mail parce que les notifications par e-mail sont activées. Modifiez-les dans Mon Bragnan, Notifications.",
    digest_subject: "Bragnan : {n} notifications",
    digest_intro: "Voici ce qui s'est passé depuis votre dernier résumé :",
    birthday_today: "C'est l'anniversaire de {name} aujourd'hui",
    birthday_soon: "L'anniversaire de {name} est dans une semaine",
    birthday_age: "{name} fête ses {age} ans.",
    test_title: "Notification de test",
    test_body: "Les notifications vous parviennent ici.",
    update_title: "Bragnan {version} est disponible",
    update_body: "Découvrez les nouveautés dans Administration, Mises à jour. Rien n'est installé tant que vous ne mettez pas à jour.",
    submission_title: "{app} {version} attend une revue",
    submission_body: "Examinez-la dans Apps, Publier : les vérifications, autorisations et fichiers y sont listés.",
    published_title: "{app} {version} est publiée",
    published_body: "Votre app figure dans l'index du registre. Les instances qui lisent ce registre peuvent maintenant l'ajouter.",
    rejected_title: "{app} {version} n'a pas été publiée",
    unpublished_title: "{app} {version} a été retirée du registre",
    app_request_title: "{name} demande {app}",
    app_request_body: "Installez-la depuis Apps : sa carte affiche la demande.",
    app_ready_title: "{app} est prête sur Bragnan",
    app_ready_body: "Ouvrez Apps et activez-la pour vous.",
    app_declined_title: "{app} ne sera pas installée pour le moment",
    mobile_title: "Bragnan",
    mobile_body: "Vous avez une nouvelle notification.",
};

static DE: Texts = Texts {
    open_link: "Bragnan öffnen: {url}",
    email_footer: "Sie erhalten diese E-Mail, weil E-Mail-Benachrichtigungen aktiviert sind. Ändern Sie das unter Mein Bragnan, Benachrichtigungen.",
    digest_subject: "Bragnan: {n} Benachrichtigungen",
    digest_intro: "Das ist seit Ihrer letzten Zusammenfassung passiert:",
    birthday_today: "{name} hat heute Geburtstag",
    birthday_soon: "{name} hat in einer Woche Geburtstag",
    birthday_age: "{name} wird {age}.",
    test_title: "Testbenachrichtigung",
    test_body: "Benachrichtigungen erreichen Sie hier.",
    update_title: "Bragnan {version} ist verfügbar",
    update_body: "Lesen Sie die Neuerungen unter Administration, Updates. Nichts wird installiert, bevor Sie aktualisieren.",
    submission_title: "{app} {version} wartet auf Prüfung",
    submission_body: "Prüfen Sie sie unter Apps, Veröffentlichen: Prüfungen, Berechtigungen und Dateien sind dort aufgeführt.",
    published_title: "{app} {version} ist veröffentlicht",
    published_body: "Ihre App steht im Index der Registry. Instanzen, die diese Registry lesen, können sie jetzt hinzufügen.",
    rejected_title: "{app} {version} wurde nicht veröffentlicht",
    unpublished_title: "{app} {version} wurde aus der Registry entfernt",
    app_request_title: "{name} wünscht sich {app}",
    app_request_body: "Installieren Sie sie unter Apps: Ihre Karte zeigt die Anfrage.",
    app_ready_title: "{app} ist auf Bragnan bereit",
    app_ready_body: "Öffnen Sie Apps und schalten Sie sie für sich ein.",
    app_declined_title: "{app} wird vorerst nicht installiert",
    mobile_title: "Bragnan",
    mobile_body: "Du hast eine neue Benachrichtigung.",
};

static ES: Texts = Texts {
    open_link: "Abrir Bragnan: {url}",
    email_footer: "Recibes este correo porque las notificaciones por correo están activadas. Cámbialo en Mi Bragnan, Notificaciones.",
    digest_subject: "Bragnan: {n} notificaciones",
    digest_intro: "Esto es lo que ha pasado desde tu último resumen:",
    birthday_today: "Hoy es el cumpleaños de {name}",
    birthday_soon: "El cumpleaños de {name} es dentro de una semana",
    birthday_age: "{name} cumple {age} años.",
    test_title: "Notificación de prueba",
    test_body: "Las notificaciones te llegan aquí.",
    update_title: "Bragnan {version} está disponible",
    update_body: "Consulta las novedades en Administración, Actualizaciones. No se instala nada hasta que actualices.",
    submission_title: "{app} {version} espera revisión",
    submission_body: "Revísala en Apps, Publicar: allí se listan las comprobaciones, los permisos y los archivos.",
    published_title: "{app} {version} está publicada",
    published_body: "Tu app está en el índice del registro. Las instancias que leen este registro ya pueden añadirla.",
    rejected_title: "{app} {version} no se ha publicado",
    unpublished_title: "{app} {version} se ha retirado del registro",
    app_request_title: "{name} pide {app}",
    app_request_body: "Instálala desde Apps: su tarjeta muestra la solicitud.",
    app_ready_title: "{app} está lista en Bragnan",
    app_ready_body: "Abre Apps y actívala para ti.",
    app_declined_title: "{app} no se instalará por ahora",
    mobile_title: "Bragnan",
    mobile_body: "Tienes una notificación nueva.",
};

static IT: Texts = Texts {
    open_link: "Apri Bragnan: {url}",
    email_footer: "Ricevi questa email perché le notifiche via email sono attive. Puoi cambiarlo in Il mio Bragnan, Notifiche.",
    digest_subject: "Bragnan: {n} notifiche",
    digest_intro: "Ecco cosa è successo dall'ultimo riepilogo:",
    birthday_today: "Oggi è il compleanno di {name}",
    birthday_soon: "Il compleanno di {name} è tra una settimana",
    birthday_age: "{name} compie {age} anni.",
    test_title: "Notifica di prova",
    test_body: "Le notifiche ti arrivano qui.",
    update_title: "Bragnan {version} è disponibile",
    update_body: "Leggi le novità in Amministrazione, Aggiornamenti. Nulla viene installato finché non aggiorni.",
    submission_title: "{app} {version} attende la revisione",
    submission_body: "Esaminala in App, Pubblica: lì trovi i controlli, i permessi e i file.",
    published_title: "{app} {version} è pubblicata",
    published_body: "La tua app è nell'indice del registro. Le istanze che leggono questo registro ora possono aggiungerla.",
    rejected_title: "{app} {version} non è stata pubblicata",
    unpublished_title: "{app} {version} è stata rimossa dal registro",
    app_request_title: "{name} chiede {app}",
    app_request_body: "Installala da App: la sua scheda mostra la richiesta.",
    app_ready_title: "{app} è pronta su Bragnan",
    app_ready_body: "Apri App e attivala per te.",
    app_declined_title: "{app} non verrà installata per ora",
    mobile_title: "Bragnan",
    mobile_body: "Hai una nuova notifica.",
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
            for (a, b) in [
                (t.submission_title, EN.submission_title),
                (t.published_title, EN.published_title),
                (t.rejected_title, EN.rejected_title),
                (t.unpublished_title, EN.unpublished_title),
                (t.app_request_title, EN.app_request_title),
                (t.app_ready_title, EN.app_ready_title),
                (t.app_declined_title, EN.app_declined_title),
            ] {
                assert_eq!(holes(a), holes(b));
            }
        }
        assert_eq!(
            fill(EN.birthday_age, &[("name", "Ada"), ("age", "36")]),
            "Ada turns 36."
        );
        assert!(std::ptr::eq(texts("xx"), &EN));
    }
}
