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
    /// The test email of Administration, Outgoing email.
    pub outgoing_title: &'static str,
    pub outgoing_body: &'static str,
    /// `{version}`
    pub update_title: &'static str,
    pub update_body: &'static str,
    /// `{domain}`: a verified domain no longer reaches the server (ADR-0075).
    pub domain_failing_title: &'static str,
    pub domain_failing_body: &'static str,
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
    /// A tool call of the assistant waits for the person's approval.
    pub approval_title: &'static str,
    /// `{action}`: the tool's title.
    pub approval_body: &'static str,
    /// `{name}`: a program the assistant wrote for an automation waits for approval (ADR-0066).
    pub script_title: &'static str,
    pub script_body: &'static str,
    /// Pushes to the mobile app carry no content (ADR-0033): this line only.
    pub mobile_title: &'static str,
    pub mobile_body: &'static str,
    /// Subject names of the themes, in the order of [`crate::subjects::THEMES`] (ADR-0068).
    pub themes: [&'static str; 9],
    /// A subject's digest has one new message.
    pub one_new: &'static str,
    /// `{n}`: a subject's digest has several new messages.
    pub many_new: &'static str,
    /// `{subject}`: the first line of a subject's digest.
    pub subject_digest_intro: &'static str,
    /// The page that hands the GitHub App's manifest to GitHub (ADR-0078).
    pub github_page_title: &'static str,
    pub github_page_body: &'static str,
    pub github_page_continue: &'static str,
    pub github_page_back: &'static str,
    /// `{repository}`: a review is asked of the person; the body is the pull request's title.
    pub github_review_title: &'static str,
    /// `{repository}`: an issue or pull request is assigned to the person; the body is its title.
    pub github_assigned_title: &'static str,
    /// `{repository}`: the person's GitHub login is mentioned; the body is the title.
    pub github_mentioned_title: &'static str,
    /// `{account}`: an installation was removed or suspended on GitHub.
    pub github_removed_title: &'static str,
    pub github_removed_body: &'static str,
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
    outgoing_title: "Bragnan can send email",
    outgoing_body: "This message was sent from the outgoing email account set up in Bragnan. Notifications by email will arrive the same way.",
    update_title: "Bragnan {version} is available",
    update_body: "Read what is new in Administration, Updates. Nothing is installed until you update.",
    domain_failing_title: "{domain} no longer reaches Bragnan",
    domain_failing_body: "Its DNS records changed: it no longer points to this server. Check them in Administration, Domains.",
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
    approval_title: "Your approval is needed",
    approval_body: "{action}: Bragnan waits for your answer.",
    script_title: "{name}: a program waits for your approval",
    script_body: "Read it in Automations, with the sites it may reach, then approve it or not.",
    mobile_title: "Bragnan",
    mobile_body: "You have a new notification.",
    themes: [
        "Waiting for you",
        "Reminders",
        "Tasks",
        "People",
        "Files",
        "Apps",
        "GitHub",
        "Administration",
        "Other",
    ],
    one_new: "1 new message",
    many_new: "{n} new messages",
    subject_digest_intro: "What is new in {subject}:",
    github_page_title: "Create the GitHub App",
    github_page_body: "GitHub opens to show the app's name and permissions. Nothing is created until you confirm there.",
    github_page_continue: "Continue on GitHub",
    github_page_back: "Back to Bragnan",
    github_review_title: "{repository}: your review is asked",
    github_assigned_title: "{repository}: assigned to you",
    github_mentioned_title: "{repository}: you are mentioned",
    github_removed_title: "GitHub: {account} is no longer connected",
    github_removed_body: "Bragnan can no longer reach its repositories. Add it again in My Bragnan, GitHub.",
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
    outgoing_title: "Bragnan peut envoyer des e-mails",
    outgoing_body: "Ce message a été envoyé depuis le compte de courrier sortant configuré dans Bragnan. Les notifications par e-mail arriveront de la même façon.",
    update_title: "Bragnan {version} est disponible",
    update_body: "Découvrez les nouveautés dans Administration, Mises à jour. Rien n'est installé tant que vous ne mettez pas à jour.",
    domain_failing_title: "{domain} ne mène plus à Bragnan",
    domain_failing_body: "Ses enregistrements DNS ont changé : il ne pointe plus vers ce serveur. Vérifiez-les dans Administration, Domaines.",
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
    approval_title: "Votre accord est nécessaire",
    approval_body: "{action} : Bragnan attend votre réponse.",
    script_title: "{name} : un programme attend votre accord",
    script_body: "Lisez-le dans Automatisations, avec les sites qu'il peut joindre, puis approuvez-le ou non.",
    mobile_title: "Bragnan",
    mobile_body: "Vous avez une nouvelle notification.",
    themes: [
        "En attente de vous",
        "Rappels",
        "Tâches",
        "Personnes",
        "Fichiers",
        "Applications",
        "GitHub",
        "Administration",
        "Autres",
    ],
    one_new: "1 nouveau message",
    many_new: "{n} nouveaux messages",
    subject_digest_intro: "Les nouveautés de « {subject} » :",
    github_page_title: "Créer l'app GitHub",
    github_page_body: "GitHub s'ouvre pour montrer le nom et les permissions de l'app. Rien n'est créé avant votre confirmation là-bas.",
    github_page_continue: "Continuer sur GitHub",
    github_page_back: "Retour à Bragnan",
    github_review_title: "{repository} : votre relecture est demandée",
    github_assigned_title: "{repository} : qui vous est assigné",
    github_mentioned_title: "{repository} : vous êtes mentionné",
    github_removed_title: "GitHub : {account} n'est plus connecté",
    github_removed_body: "Bragnan ne peut plus atteindre ses dépôts. Ajoutez-le à nouveau dans Mon Bragnan, GitHub.",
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
    outgoing_title: "Bragnan kann E-Mails senden",
    outgoing_body: "Diese Nachricht wurde über das in Bragnan eingerichtete Konto für ausgehende E-Mails gesendet. Benachrichtigungen per E-Mail kommen auf demselben Weg an.",
    update_title: "Bragnan {version} ist verfügbar",
    update_body: "Lesen Sie die Neuerungen unter Administration, Updates. Nichts wird installiert, bevor Sie aktualisieren.",
    domain_failing_title: "{domain} führt nicht mehr zu Bragnan",
    domain_failing_body: "Seine DNS-Einträge haben sich geändert: Er zeigt nicht mehr auf diesen Server. Prüfen Sie sie unter Administration, Domains.",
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
    approval_title: "Deine Zustimmung ist nötig",
    approval_body: "{action}: Bragnan wartet auf deine Antwort.",
    script_title: "{name}: ein Programm wartet auf deine Zustimmung",
    script_body: "Lies es unter Automationen, mit den Websites, die es erreichen darf, und gib es frei oder nicht.",
    mobile_title: "Bragnan",
    mobile_body: "Du hast eine neue Benachrichtigung.",
    themes: [
        "Wartet auf dich",
        "Erinnerungen",
        "Aufgaben",
        "Personen",
        "Dateien",
        "Apps",
        "GitHub",
        "Verwaltung",
        "Sonstiges",
    ],
    one_new: "1 neue Nachricht",
    many_new: "{n} neue Nachrichten",
    subject_digest_intro: "Neu in „{subject}“:",
    github_page_title: "GitHub-App erstellen",
    github_page_body: "GitHub öffnet sich und zeigt Namen und Berechtigungen der App. Erst wenn du dort bestätigst, wird etwas erstellt.",
    github_page_continue: "Weiter zu GitHub",
    github_page_back: "Zurück zu Bragnan",
    github_review_title: "{repository}: dein Review wird erbeten",
    github_assigned_title: "{repository}: dir zugewiesen",
    github_mentioned_title: "{repository}: du wirst erwähnt",
    github_removed_title: "GitHub: {account} ist nicht mehr verbunden",
    github_removed_body: "Bragnan erreicht seine Repositories nicht mehr. Füge es in Mein Bragnan, GitHub wieder hinzu.",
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
    outgoing_title: "Bragnan puede enviar correos",
    outgoing_body: "Este mensaje se ha enviado desde la cuenta de correo saliente configurada en Bragnan. Las notificaciones por correo llegarán de la misma forma.",
    update_title: "Bragnan {version} está disponible",
    update_body: "Consulta las novedades en Administración, Actualizaciones. No se instala nada hasta que actualices.",
    domain_failing_title: "{domain} ya no lleva a Bragnan",
    domain_failing_body: "Sus registros DNS han cambiado: ya no apunta a este servidor. Revísalos en Administración, Dominios.",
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
    approval_title: "Se necesita tu aprobación",
    approval_body: "{action}: Bragnan espera tu respuesta.",
    script_title: "{name}: un programa espera tu aprobación",
    script_body: "Léelo en Automatizaciones, con los sitios a los que puede acceder, y apruébalo o no.",
    mobile_title: "Bragnan",
    mobile_body: "Tienes una notificación nueva.",
    themes: [
        "Esperando tu respuesta",
        "Recordatorios",
        "Tareas",
        "Personas",
        "Archivos",
        "Aplicaciones",
        "GitHub",
        "Administración",
        "Otros",
    ],
    one_new: "1 mensaje nuevo",
    many_new: "{n} mensajes nuevos",
    subject_digest_intro: "Novedades en «{subject}»:",
    github_page_title: "Crear la app de GitHub",
    github_page_body: "GitHub se abre para mostrar el nombre y los permisos de la app. No se crea nada hasta que confirmes allí.",
    github_page_continue: "Continuar en GitHub",
    github_page_back: "Volver a Bragnan",
    github_review_title: "{repository}: se pide tu revisión",
    github_assigned_title: "{repository}: asignado a ti",
    github_mentioned_title: "{repository}: te mencionan",
    github_removed_title: "GitHub: {account} ya no está conectado",
    github_removed_body: "Bragnan ya no puede acceder a sus repositorios. Vuelve a añadirlo en Mi Bragnan, GitHub.",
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
    outgoing_title: "Bragnan può inviare email",
    outgoing_body: "Questo messaggio è stato inviato dall'account di posta in uscita configurato in Bragnan. Le notifiche via email arriveranno allo stesso modo.",
    update_title: "Bragnan {version} è disponibile",
    update_body: "Leggi le novità in Amministrazione, Aggiornamenti. Nulla viene installato finché non aggiorni.",
    domain_failing_title: "{domain} non porta più a Bragnan",
    domain_failing_body: "I suoi record DNS sono cambiati: non punta più a questo server. Controllali in Amministrazione, Domini.",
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
    approval_title: "Serve la tua approvazione",
    approval_body: "{action}: Bragnan attende la tua risposta.",
    script_title: "{name}: un programma attende la tua approvazione",
    script_body: "Leggilo in Automazioni, con i siti che può raggiungere, poi approvalo o no.",
    mobile_title: "Bragnan",
    mobile_body: "Hai una nuova notifica.",
    themes: [
        "In attesa di te",
        "Promemoria",
        "Attività",
        "Persone",
        "File",
        "App",
        "GitHub",
        "Amministrazione",
        "Altro",
    ],
    one_new: "1 nuovo messaggio",
    many_new: "{n} nuovi messaggi",
    subject_digest_intro: "Le novità in «{subject}»:",
    github_page_title: "Crea l'app GitHub",
    github_page_body: "GitHub si apre per mostrare il nome e i permessi dell'app. Non viene creato nulla finché non confermi lì.",
    github_page_continue: "Continua su GitHub",
    github_page_back: "Torna a Bragnan",
    github_review_title: "{repository}: è richiesta la tua revisione",
    github_assigned_title: "{repository}: assegnato a te",
    github_mentioned_title: "{repository}: sei menzionato",
    github_removed_title: "GitHub: {account} non è più collegato",
    github_removed_body: "Bragnan non raggiunge più i suoi repository. Aggiungilo di nuovo in Il mio Bragnan, GitHub.",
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
/// The name of a theme subject in the person's language ("Other" for an unknown key).
pub fn theme_name(locale: &str, key: &str) -> &'static str {
    let t = texts(locale);
    crate::subjects::THEMES
        .iter()
        .position(|k| *k == key)
        .map_or(t.themes[t.themes.len() - 1], |i| t.themes[i])
}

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
            assert_eq!(holes(t.domain_failing_title), holes(EN.domain_failing_title));
            for (a, b) in [
                (t.submission_title, EN.submission_title),
                (t.published_title, EN.published_title),
                (t.rejected_title, EN.rejected_title),
                (t.unpublished_title, EN.unpublished_title),
                (t.app_request_title, EN.app_request_title),
                (t.app_ready_title, EN.app_ready_title),
                (t.app_declined_title, EN.app_declined_title),
                (t.many_new, EN.many_new),
                (t.subject_digest_intro, EN.subject_digest_intro),
                (t.github_review_title, EN.github_review_title),
                (t.github_assigned_title, EN.github_assigned_title),
                (t.github_mentioned_title, EN.github_mentioned_title),
                (t.github_removed_title, EN.github_removed_title),
            ] {
                assert_eq!(holes(a), holes(b));
            }
        }
        assert_eq!(
            fill(EN.birthday_age, &[("name", "Ada"), ("age", "36")]),
            "Ada turns 36."
        );
        assert!(std::ptr::eq(texts("xx"), &EN));
        assert_eq!(theme_name("en", "reminders"), "Reminders");
        assert_eq!(theme_name("fr", "approvals"), "En attente de vous");
        assert_eq!(theme_name("en", "nope"), "Other");
    }
}
