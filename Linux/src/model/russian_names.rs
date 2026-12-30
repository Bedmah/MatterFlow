// Display only. Require a known given name and a recognizable family name.
// Never try to reconstruct a person's name from a login, email or initials.
use std::{collections::HashMap, sync::LazyLock};
#[path = "name_decoder.rs"]
mod decoder;

type Index = HashMap<String, &'static str>;

fn index(list: &'static str) -> Index {
    let mut names = Index::new();
    for entry in list.split_whitespace() {
        let mut parts = entry.split('=');
        let name = parts.next().unwrap();
        names.insert(crate::directory::latin(name).unwrap(), name);
        for spelling in parts {
            names.insert(spelling.to_owned(), name);
        }
    }
    names
}

static GIVEN: LazyLock<Index> = LazyLock::new(|| {
    let mut names = index(include_str!("../../assets/names/given.txt"));
    // Passport spellings coexist with the usual English transliterations.
    for name in include_str!("../../assets/names/given.txt").lines() {
        let key = crate::directory::latin(name)
            .unwrap()
            .replace("ya", "ia")
            .replace("yu", "iu")
            .replace('y', "i");
        names.entry(key).or_insert(name);
    }
    names.extend(index(
        "
Александр=alexander=alexandr=aleksander Алексей=alexey=alexei=aleksei=aleksej
Анатолий=anatoly=anatolii Андрей=andrei=andrej Антон Аркадий=arkady=arkadii
Арсений=arseniy=arsenii Артём=artyom Артур Богдан Борис Вадим Валентин
Валерий=valery=valerii Василий=vasily=vasilii=vasiliy Вениамин Виктор=victor
Виталий=vitaly=vitalii Владимир Владислав Всеволод Вячеслав=viacheslav
Геннадий=gennady=gennadii Георгий=georgy=georgii Глеб Григорий=grigory=grigorii
Даниил Данил Денис Дмитрий=dmitry=dmitriy=dmitrii=dmitri=dmitrij Даниэль
Евгений=evgeny=evgenii=yevgeniy=yevgeny Егор=yegor Захар=zahar Иван
Игорь Илья=ilia=ilja=ilya Ильдар Кирилл Константин=constantin
Лев Леонид Максим=maxim Михаил=mihail Никита Николай=nikolai=nikolaj
Олег Павел Пётр=pyotr=piotr Роман Руслан Семён=semyon Сергей=sergei=sergej
Станислав Степан Тимофей=timofei Тимур Фёдор=fyodor Юрий=yuriy=yury=yuri=iurii
Ярослав=iaroslav Яков=iakov Рустам Марат Дамир Эдуард Эльдар
Александра=alexandra Анастасия=anastasia=anastasiia Алина Алиса Алёна=alyona
Алла Ангелина Анна Антонина Валентина Валерия=valeria=valeriia Варвара
Вера Вероника Виктория=victoria=viktoria=viktoriia Галина
Дарья=daria=dariia Диана Евгения=evgenia=evgeniia Екатерина=yekaterina
Елена=yelena Елизавета=yelizaveta Жанна Зоя Инна Ирина Карина Кира
Кристина=christina Ксения=ksenia=kseniia Лариса Лидия=lidia=lidiia
Любовь=liubov Людмила=liudmila=ludmila Маргарита Марина Мария=maria=mariia
Надежда Наталья=natalia=nataliia Нина Оксана Ольга Полина
Светлана Софья=sofya София=sofia Татьяна=tatiana=tatjana
Юлия=julia=yulia=iuliia=juliya Яна=iana Ринат Ренат Камиль Шамиль Алмаз Айдар
Эмиль Эльвира Лилия=lilia Ляйсан Рамиль Амир Алия=alia Гульнара Равиль
Матвей=matvei Артемий=artemii=artemy Мирослав Родион Савелий=savelii
Феликс=felix Марк Григорий=grigorii=grigory Елисей=elisei
",
    ));
    names
});

static FAMILY: LazyLock<Index> = LazyLock::new(|| {
    index(
        "
Алексеев=alexeev=alekseyev Александров=alexandrov Андреев=andreyev
Васильев=vasilyev=vasiliev 
Григорьев=grigoryev=grigoriev Дмитриев=dmitriyev Иванов Ильин=ilyin
Королёв=korolyov Киселёв=kiselyov Ковалёв=kovalyov Кузьмин=kuzmin
Кузнецов=kuznecov Лукьянов=lukianov Михайлов=mikhailov=mihaylov
Николаев=nikolayev Новиков Павлов Петров Семёнов=semyonov Сергеев=sergeyev
Соловьёв=solovyov=soloviev Смирнов Фёдоров=fyodorov Яковлев=iakovlev
Зайцев=zaitsev=zaytsev Белов Волков Шведов Жуков Крылов Лебедев
Романов Дьяков=diakov Бондарь Мельник Шевченко Ткаченко
Левин Широков Щукин Кузьменко Сидоренко Тимофеев=timofeyev Юдин=yudin=iudin Васильченко
Ковальчук Журавлёв=zhuravlyov Селезнёв=seleznyov Кошелёв=koshelyov
Горбачёв=gorbachev=gorbachyov Грачёв=grachyov 
Савельев=saveliev=savelyev Зиновьев=zinoviev=zinovyev Воробьёв=vorobyev=vorobyov=vorobiev
Дементьев=dementiev=dementyev Захарьев=zakhariev=zakharyev Поляков=poliakov
Прокофьев=prokofiev=prokofyev Третьяков=tretiakov
",
    )
});

fn known(key: &str) -> Option<&'static str> {
    FAMILY.get(key).copied().or_else(|| decoder::lookup(key))
}

fn family(s: &str) -> Option<String> {
    if s.len() < 3
        || s.len() > 40
        || matches!(s, "martin" | "austin" | "franklin" | "kevin" | "klein")
    {
        return None;
    }
    if let Some(name) = known(s) {
        return Some(name.to_string());
    }
    if let Some(stem) = s.strip_suffix('a')
        && ["ov", "ev", "in", "yn"]
            .iter()
            .any(|ending| stem.ends_with(ending))
        && let Some(base) = known(stem)
    {
        return Some(format!("{base}а"));
    }
    // Normalize abbreviated and feminine adjective endings before lookup.
    for (ending, male, female) in [
        ("skaya", "skiy", true),
        ("skaia", "skiy", true),
        ("tskaya", "tskiy", true),
        ("tskaia", "tskiy", true),
        ("sky", "skiy", false),
        ("tsky", "tskiy", false),
    ] {
        if let Some(stem) = s.strip_suffix(ending) {
            let key = format!("{stem}{male}");
            let male = known(&key)
                .map(str::to_owned)
                .or_else(|| decoder::decode(&key))?;
            return if female {
                Some(format!("{}ая", male.strip_suffix("ий")?))
            } else {
                Some(male)
            };
        }
    }
    // Do not turn arbitrary Latin words into names. Only infer unseen surnames
    // when their structure provides an additional signal.
    let stem = [
        "ov", "ova", "ev", "eva", "in", "ina", "yn", "yna", "skiy", "skii", "tskiy", "tskii",
        "enko", "chuk", "yuk", "yan", "ian", "yants", "ovich", "evich", "shvili", "dze", "ykh",
        "ikh", "ets", "chik", "nik", "uk", "iy", "aya", "aia", "ko", "ich", "iuk",
    ]
    .iter()
    .find_map(|suffix| s.strip_suffix(suffix))?;
    if stem.len() < 2 || !stem.contains(['a', 'e', 'i', 'o', 'u', 'y']) {
        return None;
    }
    decoder::decode(s)
}

fn middle(s: &str) -> Option<String> {
    if let Some(name) = MIDDLE.get(s) {
        return Some(name.to_string());
    }
    for (ending, ru) in [
        ("ovich", "ович"),
        ("ovna", "овна"),
        ("evich", "евич"),
        ("evna", "евна"),
    ] {
        if let Some(stem) = s.strip_suffix(ending) {
            if let Some(name) = GIVEN.get(stem) {
                if let Some(root) = name.strip_suffix(['ь', 'й']) {
                    return Some(format!(
                        "{root}{}",
                        if ending.ends_with("na") {
                            "евна"
                        } else {
                            "евич"
                        }
                    ));
                }
                return Some(format!("{name}{ru}"));
            }
            if ending.starts_with('e') {
                for suffix in ["y", "i", "iy"] {
                    if let Some(name) = GIVEN.get(&format!("{stem}{suffix}"))
                        && let Some(root) = name.strip_suffix('й')
                    {
                        return Some(format!("{root}{ru}"));
                    }
                }
            }
        }
    }
    None
}

static MIDDLE: LazyLock<Index> = LazyLock::new(|| {
    index("
Александрович=alexandrovich Александровна=alexandrovna Алексеевич=alexeevich=alekseyevich Алексеевна=alexeevna=alekseyevna
Андреевич=andreyevich Андреевна=andreyevna Анатольевич=anatolievich=anatolyevich Анатольевна=anatolievna=anatolyevna
Антонович Антоновна Артёмович=artyomovich Артёмовна=artyomovna Борисович Борисовна
Валерьевич=valerievich=valeryevich Валерьевна=valerievna=valeryevna Васильевич=vasilievich=vasilyevich Васильевна=vasilievna=vasilyevna
Викторович Викторовна Витальевич=vitalievich=vitalyevich Витальевна=vitalievna=vitalyevna Владимирович Владимировна
Владиславович Владиславовна Вячеславович Вячеславовна Григорьевич=grigorievich=grigoryevich Григорьевна=grigorievna=grigoryevna
Геннадьевич=gennadievich Геннадьевна=gennadievna
Денисович Денисовна Дмитриевич=dmitriyevich Дмитриевна=dmitriyevna Евгеньевич=evgenievich=evgenyevich Евгеньевна=evgenievna=evgenyevna
Иванович Ивановна Игоревич Игоревна Ильич Ильинична=ilyinichna Константинович Константиновна
Леонидович Леонидовна Максимович=maximovich Максимовна=maximovna Михайлович=mikhailovich Михайловна=mikhailovna
Николаевич=nikolayevich Николаевна=nikolayevna Олегович Олеговна Павлович Павловна Петрович Петровна
Романович Романовна Сергеевич=sergeyevich Сергеевна=sergeyevna Станиславович Станиславовна
Фёдорович=fyodorovich Фёдоровна=fyodorovna Юрьевич=yurievich=yuryevich Юрьевна=yurievna=yuryevna
")
});

pub(super) fn russian(first: &str, last: &str, extended: bool) -> Option<String> {
    if first.len() + last.len() > 180 || !first.is_ascii() || !last.is_ascii() {
        return None;
    }
    // Some profiles store all components in just one of the two name fields.
    let first = first.trim();
    let last = last.trim();
    let (first, last) = if first.is_empty() || last.is_empty() {
        let combined = if last.is_empty() { first } else { last };
        let (head, rest) = combined.split_once(char::is_whitespace)?;
        if GIVEN.contains_key(&head.to_ascii_lowercase()) {
            combined.rsplit_once(char::is_whitespace)?
        } else {
            (rest, head)
        }
    } else {
        (first, last)
    };
    let (first, last) = if !first.contains(char::is_whitespace)
        && !GIVEN.contains_key(&first.to_ascii_lowercase())
        && GIVEN.contains_key(&last.split_whitespace().next()?.to_ascii_lowercase())
    {
        (last, first)
    } else {
        (first, last)
    };
    let first = first.to_ascii_lowercase();
    let last = last.trim().to_ascii_lowercase();
    let mut words = first.split_whitespace();
    let mut name = GIVEN.get(words.next()?)?.to_string();
    if let Some(part) = words.next() {
        name.push(' ');
        name.push_str(&middle(part)?);
    }
    if words.next().is_some() || last.matches('-').count() > 1 {
        return None;
    }
    for (i, part) in last.split('-').enumerate() {
        if !part.bytes().all(|c| c.is_ascii_lowercase()) {
            return None;
        }
        name.push(if i == 0 { ' ' } else { '-' });
        // A foreign surname from the extra lexicon must not on its own
        // trigger Russian given-name rules or reverse the two fields.
        let mut surname = family(part)?;
        if extended
            && known(part).is_none()
            && let Some(alias) = variant(part, true)
            && alias.replace('ё', "е") != surname.replace('ё', "е")
        {
            surname = alias;
        }
        name.push_str(&surname);
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{User, display_names};

    #[test]
    fn russian_full_names() {
        for (first, last, expected) in [
            ("Dmitry", "Shvedov", "Дмитрий Шведов"),
            ("Ivanov Ivan Ivanovich", "", "Иван Иванович Иванов"),
            ("", "Elena Petrovna Smirnova", "Елена Петровна Смирнова"),
            (
                "Dmitrii Aleksandrovich",
                "Kuzmin",
                "Дмитрий Александрович Кузьмин",
            ),
            ("ALEKSEI", "Tikhonov", "Алексей Тихонов"),
            (
                "Olga Sergeevna",
                "Petrova-Sokolova",
                "Ольга Сергеевна Петрова-Соколова",
            ),
            ("Mikhail", "Vinogradov", "Михаил Виноградов"),
            ("Ilya", "Kovalev", "Илья Ковалёв"),
            ("Nikolai", "Dostoevskiy", "Николай Достоевский"),
            ("Yulia", "Zaitseva", "Юлия Зайцева"),
            ("Anastasia", "Zhukovskaya", "Анастасия Жуковская"),
            ("Maxim", "Shcherbakov", "Максим Щербаков"),
            ("Tatiana", "Vasilieva", "Татьяна Васильева"),
        ] {
            assert_eq!(
                russian(first, last, false).as_deref(),
                Some(expected),
                "{first} {last}"
            );
        }
    }

    #[test]
    fn ambiguous_and_invalid_names_stay_unchanged() {
        for (a, b) in [
            ("A.", "Ivanov"),
            ("Ivan", "Black"),
            ("Ivan", "Ivanov-Jones"),
            ("Ivan", ""),
            ("Alex", "Ivanov"),
            ("Ivan", "Petrov2"),
            ("Ivan Jr", "Petrov"),
            ("Ivan", "Петров"),
            ("Ivan", "a.ivanov"),
            ("Anna", "Martin"),
            ("Ivan", "Ivanov--Petrov"),
        ] {
            assert_eq!(russian(a, b, false), None, "{a} {b}");
        }
    }

    #[test]
    fn offline_model_and_preview() {
        for (src, expected) in [
            (
                "Miroslav Andreevich Yaroslavskii",
                "Мирослав Андреевич Ярославский",
            ),
            (
                "Rinat Kamilovich Akhmetzyanov",
                "Ринат Камилевич Ахметзянов",
            ),
            (
                "Yaroslava Grigorevna Mironova",
                "Ярослава Григорьевна Миронова",
            ),
            ("Matvei Fedorovich Khramtsov", "Матвей Фёдорович Храмцов"),
            ("Dmitry Mikhailovich Shvedov", "Дмитрий Михайлович Шведов"),
            ("Aleksandr Sergeevich Pushkin", "Александр Сергеевич Пушкин"),
            (
                "Savelii Viktorovich Kovalchuk",
                "Савелий Викторович Ковальчук",
            ),
        ] {
            assert_eq!(
                crate::model::preview_russian_name(src).as_deref(),
                Some(expected),
                "{src}"
            );
        }
        assert_eq!(decoder::decode("shcherbakov").as_deref(), Some("Щербаков"));
        assert_eq!(
            decoder::decode("iaroslavskii").as_deref(),
            Some("Ярославский")
        );
        assert_eq!(decoder::lookup("pushkin"), Some("Пушкин"));
        for invalid in [
            "",
            "john.smith",
            "I. Ivanov",
            "matvei@example.org",
            "John Smith",
        ] {
            assert_eq!(crate::model::preview_russian_name(invalid), None);
        }
    }

    #[test]
    fn original_search_and_policy() {
        let mut user = User {
            username: "test.user".into(),
            first_name: "Artem".into(),
            last_name: "Kovalev".into(),
            ..Default::default()
        };
        display_names(1, true, true);
        assert!(user.matches_local("артем ковалев"));
        assert!(user.matches_local("артём ковалёв"));
        assert!(user.matches_local("artem kovalev"));
        assert_eq!(user.original_spelling().as_deref(), Some("Artem Kovalev"));
        assert_eq!(user.standard_for((1, false, true)), "Artem Kovalev");
        assert_eq!(user.standard_for((1, true, false)), "test.user");
        assert_eq!(user.standard_for((3, true, true)), "test.user");
        user.is_bot = true;
        assert_eq!(user.title(), "Artem Kovalev");
        display_names(1, false, true);
    }
}

#[test]
#[ignore = "uses the separate evaluation file from tools/train_names.py"]
fn evaluate_transliteration() {
    let path = std::env::var("MF_NAMES_HOLDOUT").expect("MF_NAMES_HOLDOUT");
    let input = std::fs::read_to_string(path).unwrap();
    let mut matched = [0; 2];
    let mut exact = [0; 2];
    let mut total = 0;
    for row in input.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        assert_eq!(fields.len(), 3);
        for i in 0..2 {
            let prediction = family(fields[i]).unwrap_or_default();
            exact[i] += usize::from(prediction == fields[2]);
            matched[i] += usize::from(prediction.replace('ё', "е") == fields[2].replace('ё', "е"));
        }
        total += 1;
    }
    println!("N={total} exact={exact:?} normalized={matched:?}");
    assert!(total > 0 && matched.iter().all(|n| n * 10 >= total * 9));
}

// Role-specific alternatives are opt-in. Avoid translating a surname
// as a related first name when the same spelling occurs in both fields.
static VARIANTS: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
    include_str!("../../assets/names/variants.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect()
});

fn variant(word: &str, surname: bool) -> Option<String> {
    let role = if surname { 'f' } else { 'g' };
    let key = format!("{role}{word}");
    let i = VARIANTS
        .binary_search_by_key(&key.as_str(), |entry| entry.0)
        .ok()?;
    Some(VARIANTS[i].1.to_string())
}

fn extended_surname(key: &str) -> Option<String> {
    if let Some(name) = FAMILY.get(key) {
        return Some(name.to_string());
    }
    if let Some(value) = variant(key, true) {
        return Some(value);
    }
    // Older spellings such as Ivanoff or Petroff need evidence for the
    // corresponding modern surname, not a blanket change to every "-ff".
    if key.ends_with("off") || key.ends_with("eff") {
        let modern = format!("{}v", key.strip_suffix("ff")?);
        return known(&modern).map(str::to_owned);
    }
    None
}

// Explicit opt-in only. Preserve delimiters and existing Cyrillic spelling.
// Prefer recognized names, then transliterate even short or unfamiliar parts.
pub(super) fn forced(first: &str, last: &str) -> Option<String> {
    let source = format!("{} {}", first.trim(), last.trim());
    let source = source.trim();
    if source.is_empty()
        || source.len() > 512
        || source.contains(['@', '/', '\\', '_', ':'])
        || source.chars().any(|c| c.is_numeric() || c.is_control())
        || source
            .split_whitespace()
            .any(|word| word.trim_end_matches('.').contains('.'))
    {
        return None;
    }
    // Mattermost provides two fields. In the single-field preview treat
    // the final token as the surname, retaining compound surnames.
    let surname_at = if !first.trim().is_empty() && !last.trim().is_empty() {
        first.trim().len() + 1
    } else {
        source
            .rfind(char::is_whitespace)
            .map_or(usize::MAX, |i| i + 1)
    };
    let mut result = String::new();
    let mut word = String::new();
    for (offset, c) in source
        .char_indices()
        .chain(std::iter::once((source.len(), ' ')))
    {
        if c.is_ascii_alphabetic() {
            word.push(c.to_ascii_lowercase());
            continue;
        }
        let plain = match c.to_lowercase().next()? {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' | 'ā' => "a",
            'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ę' | 'ē' => "e",
            'í' | 'ì' | 'î' | 'ï' | 'ī' => "i",
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' => "o",
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => "u",
            'ñ' | 'ń' => "n",
            'č' => "ch",
            'ć' | 'ç' => "c",
            'š' => "sh",
            'ž' => "zh",
            'ł' => "l",
            'ß' => "ss",
            _ => "",
        };
        if !plain.is_empty() {
            word.push_str(plain);
            continue;
        }
        if !word.is_empty() {
            let surname = offset > surname_at;
            let text = match word.as_str() {
                "matthew" => "Мэтью".into(),
                "shakespeare" => "Шекспир".into(),
                "charles" => "Чарльз".into(),
                "jose" => "Хосе".into(),
                "alex" => "Алекс".into(),
                "john" => "Джон".into(),
                "james" => "Джеймс".into(),
                "jack" => "Джек".into(),
                "chris" => "Крис".into(),
                "smith" => "Смит".into(),
                "black" => "Блэк".into(),
                "white" => "Уайт".into(),
                "michael" => "Майкл".into(),
                "george" => "Джордж".into(),
                "brown" => "Браун".into(),
                "william" => "Уильям".into(),
                "david" => "Дэвид".into(),
                "jones" => "Джонс".into(),
                "peter" => "Питер".into(),
                "martin" => "Мартин".into(),
                _ => (if surname {
                    extended_surname(&word)
                } else {
                    variant(&word, false)
                })
                .or_else(|| GIVEN.get(&word).map(|name| name.to_string()))
                .or_else(|| middle(&word))
                .or_else(|| family(&word))
                .unwrap_or_else(|| phonetic(&word)),
            };
            result.push_str(&text);
            word.clear();
        }
        result.push(c);
    }
    result.pop();
    (result != source).then_some(result)
}

fn phonetic(mut s: &str) -> String {
    let mut text = String::new();
    while !s.is_empty() {
        let (size, letters) = [
            ("shch", "щ"),
            ("sch", "ш"),
            ("tch", "ч"),
            ("zh", "ж"),
            ("kh", "х"),
            ("ch", "ч"),
            ("sh", "ш"),
            ("th", "т"),
            ("ph", "ф"),
            ("ck", "к"),
            ("ts", "ц"),
            ("yu", "ю"),
            ("ya", "я"),
            ("yo", "ё"),
            ("ye", "е"),
            ("qu", "кв"),
            ("oo", "у"),
            ("ee", "и"),
            ("ay", "ай"),
            ("ey", "ей"),
            ("oy", "ой"),
        ]
        .into_iter()
        .find(|(prefix, _)| s.starts_with(prefix))
        .map(|(prefix, letters)| (prefix.len(), letters))
        .unwrap_or_else(|| {
            let letters = [
                "а", "б", "к", "д", "е", "ф", "г", "х", "и", "дж", "к", "л", "м", "н", "о", "п",
                "к", "р", "с", "т", "у", "в", "в", "кс", "и", "з",
            ];
            (1, letters[(s.as_bytes()[0] - b'a') as usize])
        });
        text.push_str(letters);
        s = &s[size..];
    }
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

#[test]
fn forced_names_are_local_and_respect_visibility() {
    use crate::model::{User, display_names, display_names_with_force, localized_name};
    let mut u = User {
        username: "c.black".into(),
        first_name: "Chris".into(),
        last_name: "Black".into(),
        ..Default::default()
    };
    display_names_with_force((1, true, true), true);
    assert_eq!(u.title(), "Крис Блэк");
    assert_eq!(u.original_spelling().as_deref(), Some("Chris Black"));
    assert!(u.matches_local("крис") && u.matches_local("black"));
    assert_eq!(u.standard_with_force((1, false, true), true), "Chris Black");
    assert_eq!(u.standard_with_force((1, true, false), true), "c.black");
    assert_eq!(u.standard_with_force((3, true, true), true), "c.black");
    u.nickname = "Sky".into();
    assert_eq!(u.standard_with_force((2, true, true), true), "Sky");
    u.is_bot = true;
    assert_eq!(u.title(), "Chris Black");
    display_names(1, false, true);
    for (name, expected) in [
        ("John Smith", "Джон Смит"),
        ("José Black", "Хосе Блэк"),
        ("Иван White", "Иван Уайт"),
        ("A. Black-Jones", "А. Блэк-Джонс"),
        ("Alexey Petrov", "Алексей Петров"),
    ] {
        assert_eq!(
            localized_name(name, "", true).as_deref(),
            Some(expected),
            "{name}"
        );
    }
    for text in [
        "",
        "a.smith",
        "name@host.org",
        "@alex",
        "Иван Петров",
        "bot_007",
    ] {
        assert!(localized_name(text, "", true).is_none());
    }
    assert_eq!(localized_name("Chris Black", "", false), None);
    for c in b'a'..=b'z' {
        assert!(
            phonetic(&(c as char).to_string())
                .chars()
                .all(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
        );
    }
}

#[test]
fn extended_variants_are_scoped_and_sorted() {
    use crate::model::localized_name;
    assert!(VARIANTS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    for (first, last, expected) in [
        ("Bruce", "Willis", "Брюс Уиллис"),
        ("Artiom", "Kuznetcov", "Артём Кузнецов"),
        ("Andrej", "Ivanoff", "Андрей Иванов"),
        ("Sergey", "Vassiliev", "Сергей Васильев"),
        ("Stephen", "King", "Стивен Кинг"),
        ("Andrew", "Smith", "Эндрю Смит"),
        ("Dmitry", "Shvedov", "Дмитрий Шведов"),
        ("Ivan", "Alferov", "Иван Алферов"),
        ("George", "Washington", "Джордж Вашингтон"),
    ] {
        assert_eq!(
            localized_name(first, last, true).as_deref(),
            Some(expected),
            "{first} {last}"
        );
        assert_eq!(
            localized_name(&format!("{first} {last}"), "", true).as_deref(),
            Some(expected)
        );
    }
    assert!(localized_name("Bruce", "Willis", false).is_none());
    assert_eq!(localized_name("Chris", "Black", false), None);
}

#[test]
#[ignore = "uses the separate evaluation file from tools/import_name_variants.py"]
fn evaluate_international_names() {
    let rows = std::fs::read_to_string(std::env::var("MF_VARIANTS_HOLDOUT").unwrap()).unwrap();
    let mut exact = 0;
    let mut total = 0;
    for line in rows.lines() {
        let v: Vec<_> = line.split('\t').collect();
        let name = crate::model::localized_name(v[0], v[1], true).unwrap_or_default();
        exact += usize::from(name == format!("{} {}", v[2], v[3]));
        total += 1;
    }
    println!("Exact full names {exact}/{total}");
    assert!(total > 0 && exact * 100 >= total * 48);
}
