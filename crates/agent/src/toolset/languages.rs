//! Everyday requests in every language, and the tool each one needs: how often it is offered by words
//! alone, on an instance without an embedding model. English words only used to find about none of them
//! outside of English (`cargo test -p bragnan-agent languages -- --nocapture` prints both).
#![allow(clippy::unwrap_used)]

use super::{MAX_OFFERED, VectorCache, select};
use crate::tools::Registry;

/// What each request of a language asks for, in this order.
const TOOLS: [&str; 5] = [
    "mail_send",
    "calendar_create_event",
    "create_reminder",
    "delete_task",
    "calendar_find_free_time",
];

const REQUESTS: [(&str, [&str; 5]); 22] = [
    (
        "en",
        [
            "Send an email to Marie about lunch on Thursday",
            "Add the dentist to my calendar on Friday at 3pm",
            "Set a reminder tomorrow at 9 to call the bank",
            "Delete the task about the garden",
            "Find free time next week for a meeting with Paul",
        ],
    ),
    (
        "fr",
        [
            "Envoie un e-mail à Marie pour le déjeuner de jeudi",
            "Ajoute le dentiste à mon agenda vendredi à 15 h",
            "Mets-moi un rappel demain à 9 h pour appeler la banque",
            "Supprime la tâche sur le jardin",
            "Trouve un créneau libre la semaine prochaine pour voir Paul",
        ],
    ),
    (
        "de",
        [
            "Schick Marie eine E-Mail wegen des Mittagessens am Donnerstag",
            "Trag den Zahnarzt am Freitag um 15 Uhr in meinen Kalender ein",
            "Erstelle eine Erinnerung für morgen um 9, die Bank anzurufen",
            "Lösche die Aufgabe über den Garten",
            "Finde nächste Woche freie Zeit für ein Treffen mit Paul",
        ],
    ),
    (
        "es",
        [
            "Envía un correo a Marie sobre la comida del jueves",
            "Añade el dentista a mi calendario el viernes a las 15",
            "Ponme un recordatorio mañana a las 9 para llamar al banco",
            "Elimina la tarea del jardín",
            "Busca tiempo libre la semana que viene para ver a Paul",
        ],
    ),
    (
        "it",
        [
            "Invia un'email a Marie per il pranzo di giovedì",
            "Aggiungi il dentista al mio calendario venerdì alle 15",
            "Crea un promemoria per domani alle 9 per chiamare la banca",
            "Elimina l'attività sul giardino",
            "Trova del tempo libero la prossima settimana per vedere Paul",
        ],
    ),
    (
        "pt",
        [
            "Envie um e-mail para Marie sobre o almoço de quinta-feira",
            "Adicione o dentista ao meu calendário na sexta às 15h",
            "Crie um lembrete amanhã às 9 para ligar para o banco",
            "Exclua a tarefa do jardim",
            "Encontre um horário livre na próxima semana para ver Paul",
        ],
    ),
    (
        "nl",
        [
            "Stuur Marie een e-mail over de lunch van donderdag",
            "Zet de tandarts vrijdag om 15 uur in mijn agenda",
            "Maak een herinnering voor morgen om 9 uur om de bank te bellen",
            "Verwijder de taak over de tuin",
            "Zoek volgende week vrije tijd voor een afspraak met Paul",
        ],
    ),
    (
        "sv",
        [
            "Skicka ett e-postmeddelande till Marie om lunchen på torsdag",
            "Lägg till tandläkaren i min kalender på fredag klockan 15",
            "Skapa en påminnelse i morgon klockan 9 om att ringa banken",
            "Ta bort uppgiften om trädgården",
            "Hitta ledig tid nästa vecka för ett möte med Paul",
        ],
    ),
    (
        "da",
        [
            "Send en e-mail til Marie om frokosten på torsdag",
            "Føj tandlægen til min kalender fredag kl. 15",
            "Opret en påmindelse i morgen kl. 9 om at ringe til banken",
            "Slet opgaven om haven",
            "Find ledig tid i næste uge til et møde med Paul",
        ],
    ),
    (
        "nb",
        [
            "Send en e-post til Marie om lunsjen på torsdag",
            "Legg tannlegen inn i kalenderen min fredag kl. 15",
            "Lag en påminnelse i morgen kl. 9 om å ringe banken",
            "Slett oppgaven om hagen",
            "Finn ledig tid neste uke til et møte med Paul",
        ],
    ),
    (
        "fi",
        [
            "Lähetä Marielle sähköposti torstain lounaasta",
            "Lisää hammaslääkäri kalenteriini perjantaina kello 15",
            "Aseta muistutus huomiselle kello 9 soittaa pankkiin",
            "Poista puutarhaa koskeva tehtävä",
            "Etsi vapaata aikaa ensi viikolta tapaamiselle Paulin kanssa",
        ],
    ),
    (
        "ru",
        [
            "Отправь Мари письмо про обед в четверг",
            "Добавь стоматолога в мой календарь на пятницу в 15:00",
            "Поставь напоминание на завтра в 9 позвонить в банк",
            "Удали задачу про сад",
            "Найди свободное время на следующей неделе для встречи с Полем",
        ],
    ),
    (
        "uk",
        [
            "Надішли Марі електронний лист про обід у четвер",
            "Додай стоматолога до мого календаря на п'ятницю о 15:00",
            "Постав нагадування на завтра о 9 подзвонити в банк",
            "Видали завдання про сад",
            "Знайди вільний час наступного тижня для зустрічі з Полем",
        ],
    ),
    (
        "tr",
        [
            "Marie'ye perşembe öğle yemeği hakkında bir e-posta gönder",
            "Dişçiyi cuma saat 15'te takvimime ekle",
            "Yarın saat 9'da bankayı aramam için bir hatırlatıcı oluştur",
            "Bahçe ile ilgili görevi sil",
            "Paul ile görüşmek için gelecek hafta boş zaman bul",
        ],
    ),
    (
        "az",
        [
            "Marieyə cümə axşamı nahar haqqında e-poçt göndər",
            "Diş həkimini cümə günü saat 15-də təqvimimə əlavə et",
            "Sabah saat 9-da banka zəng etmək üçün xatırlatma yarat",
            "Bağ haqqında tapşırığı sil",
            "Paul ilə görüş üçün gələn həftə boş vaxt tap",
        ],
    ),
    (
        "ar",
        [
            "أرسل بريدًا إلكترونيًا إلى ماري عن غداء الخميس",
            "أضف موعد طبيب الأسنان إلى التقويم يوم الجمعة الساعة 3",
            "أنشئ تذكيرًا غدًا الساعة 9 للاتصال بالبنك",
            "احذف المهمة الخاصة بالحديقة",
            "ابحث عن وقت فراغ الأسبوع القادم للقاء بول",
        ],
    ),
    (
        "hi",
        [
            "मैरी को गुरुवार के लंच के बारे में ईमेल भेजो",
            "शुक्रवार को 3 बजे दंत चिकित्सक को मेरे कैलेंडर में जोड़ो",
            "कल 9 बजे बैंक को फ़ोन करने का रिमाइंडर सेट करो",
            "बगीचे वाला कार्य हटाओ",
            "अगले हफ़्ते पॉल से मिलने के लिए खाली समय खोजो",
        ],
    ),
    (
        "hy",
        [
            "Ուղարկիր Մարիին էլ. նամակ հինգշաբթի օրվա ճաշի մասին",
            "Ավելացրու ատամնաբույժին իմ օրացույցում ուրբաթ ժամը 15-ին",
            "Ստեղծիր հիշեցում վաղը ժամը 9-ին բանկ զանգելու համար",
            "Ջնջիր այգու մասին առաջադրանքը",
            "Գտիր ազատ ժամանակ հաջորդ շաբաթ Պոլի հետ հանդիպման համար",
        ],
    ),
    (
        "ka",
        [
            "გაუგზავნე მარის ელფოსტა ხუთშაბათის ლანჩის შესახებ",
            "დაამატე სტომატოლოგი ჩემს კალენდარში პარასკევს 15 საათზე",
            "დააყენე შეხსენება ხვალ 9 საათზე ბანკში დასარეკად",
            "წაშალე ბაღის დავალება",
            "იპოვე თავისუფალი დრო მომავალ კვირას პოლთან შესახვედრად",
        ],
    ),
    (
        "zh",
        [
            "给玛丽发送一封关于周四午餐的电子邮件",
            "把周五下午三点看牙医加到我的日历",
            "设置明天九点给银行打电话的提醒",
            "删除关于花园的任务",
            "找一下下周和保罗见面的空闲时间",
        ],
    ),
    (
        "ja",
        [
            "木曜日のランチについてマリーにメールを送信して",
            "金曜日の15時に歯医者をカレンダーに追加して",
            "明日9時に銀行に電話するリマインダーを設定して",
            "庭のタスクを削除して",
            "来週ポールと会うための空き時間を探して",
        ],
    ),
    (
        "ko",
        [
            "마리에게 목요일 점심에 대한 이메일을 보내 줘",
            "금요일 오후 3시에 치과를 내 캘린더에 추가해 줘",
            "내일 9시에 은행에 전화하라는 알림을 설정해 줘",
            "정원에 대한 작업을 삭제해 줘",
            "다음 주에 폴과 만날 빈 시간을 찾아 줘",
        ],
    ),
];

/// How many of the requests of a language are offered their tool, and those that are not.
async fn found(r: &Registry, requests: &[&str; 5], locale: &str) -> (usize, Vec<&'static str>) {
    let mut missed = Vec::new();
    for (request, tool) in requests.iter().zip(TOOLS) {
        let offered = select(r, request, locale, None, &VectorCache::default(), MAX_OFFERED).await;
        if !offered.contains(tool) {
            missed.push(tool);
        }
    }
    (TOOLS.len() - missed.len(), missed)
}

#[tokio::test]
async fn a_request_finds_its_tool_in_every_language() {
    let r = Registry::builtin()
        .with_mail(bragnan_mail::Settings::default())
        .with_calendar(bragnan_calendar::Settings::default())
        .with_service_events(Default::default());
    for tool in TOOLS {
        let known = r.get(tool).map(|t| t.def().core);
        assert_eq!(known, Some(false), "{tool} is there, and has to be found");
    }
    assert_eq!(REQUESTS.len(), bragnan_core::locale::LOCALES.len());
    let (mut all, mut before) = (0, 0);
    let mut poor = Vec::new();
    for (locale, requests) in &REQUESTS {
        let (english, _) = found(&r, requests, "en").await;
        let (here, missed) = found(&r, requests, locale).await;
        println!("{locale}: {english} of 5 by English words, {here} with its own; missed {missed:?}");
        all += here;
        before += english;
        if here < 4 {
            poor.push((locale, missed));
        }
    }
    println!("all: {before} of 110 by English words, {all} with their own");
    assert!(
        poor.is_empty(),
        "languages in which words find too little: {poor:?}"
    );
}

#[tokio::test]
async fn a_table_to_keep_is_made_with_the_tool_that_makes_it() {
    let r = Registry::builtin();
    for (locale, request) in [
        ("en", "Make me a table to follow my job applications"),
        ("fr", "Crée-moi un tableau pour suivre mes candidatures"),
        (
            "de",
            "Erstelle mir eine Tabelle, um meine Bewerbungen zu verfolgen",
        ),
        ("es", "Hazme una tabla para seguir mis candidaturas"),
    ] {
        let offered = select(&r, request, locale, None, &VectorCache::default(), MAX_OFFERED).await;
        assert!(
            offered.contains(crate::tools::tables::CHANGE),
            "{locale}: {offered:?}"
        );
    }
}
