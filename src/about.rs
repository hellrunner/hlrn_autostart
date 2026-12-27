//! Plain-language notes for known programs.
//! Pattern: "=x" the exact name, "\\x" part of the path, otherwise part of the name.
const KNOWN: &[(&str, &str, Option<&str>)] = &[
    ("msiafterburner", "Разгон и андервольт видеокарты.", Some("Без автозапуска разгон и андервольт не применятся.")),
    ("nzxt cam", "Управляет вентиляторами и подсветкой NZXT.", Some("Без него вентиляторы могут работать по стандартной кривой. Следи за температурой.")),
    ("nzxt.cam", "Управляет вентиляторами и подсветкой NZXT.", Some("Без него вентиляторы могут работать по стандартной кривой. Следи за температурой.")),
    ("camservice", "Служба NZXT CAM: датчики и вентиляторы.", Some("Нужна для работы NZXT CAM.")),
    ("nvcontainer", "Служба видеокарты NVIDIA: панель управления, оверлей.", Some("Лучше не трогать: могут пропасть функции драйвера.")),
    ("nvdisplay", "Служба драйвера NVIDIA.", Some("Лучше не трогать.")),
    ("radeonsoftware", "Панель драйвера AMD Radeon.", Some("Без неё не применятся профили и разгон видеокарты.")),
    ("rthdvcpl", "Панель звука Realtek.", None),
    ("icue", "Подсветка и вентиляторы Corsair.", Some("Вентиляторы и подсветка могут вернуться к заводским настройкам.")),
    ("lghub", "Мыши, клавиатуры и гарнитуры Logitech.", Some("Не применятся свои кнопки, DPI и подсветка.")),
    ("razer", "Устройства Razer: кнопки, DPI, подсветка.", Some("Не применятся свои настройки устройств.")),
    ("steelseries", "Устройства SteelSeries: кнопки, звук, подсветка.", Some("Не применятся свои настройки устройств.")),
    ("fancontrol", "Управляет вентиляторами.", Some("Вентиляторы вернутся к настройкам BIOS.")),
    ("=ds5bridge", "Мост для геймпада DualSense.", None),
    ("=smooth", "Замена панели задач и меню Пуск.", Some("Если выключить, вернётся обычная панель Windows.")),
    ("wallpaper32", "Живые обои Wallpaper Engine.", None),
    ("wallpaper64", "Живые обои Wallpaper Engine.", None),
    ("lightshot", "Скриншоты.", None),
    ("punto", "Переключает раскладку клавиатуры.", None),
    ("=steam", "Магазин и запуск игр.", None),
    ("epicgames", "Магазин игр Epic.", None),
    ("eadesktop", "Магазин игр EA.", None),
    ("ubisoftconnect", "Магазин игр Ubisoft.", None),
    ("battle.net", "Магазин игр Blizzard.", None),
    ("goggalaxy", "Магазин игр GOG.", None),
    ("galaxyclient", "Магазин игр GOG.", None),
    ("vgtray", "Античит Riot Vanguard.", Some("Без него не запустятся Valorant и League of Legends.")),
    ("=vgc", "Античит Riot Vanguard.", Some("Без него не запустятся Valorant и League of Legends.")),
    ("telemost", "Видеозвонки Яндекса.", None),
    ("discord", "Чат и голосовая связь.", None),
    ("telegram", "Мессенджер.", None),
    ("whatsapp", "Мессенджер.", None),
    ("viber", "Мессенджер.", None),
    ("skype", "Звонки и чат.", None),
    ("=zoom", "Видеозвонки.", None),
    ("teams", "Рабочий чат и звонки Microsoft.", None),
    ("slack", "Рабочий чат.", None),
    ("spotify", "Музыка.", None),
    ("ituneshelper", "Запускает iTunes при подключении iPhone.", None),
    ("onedrivesetup", "Установщик OneDrive от Microsoft.", None),
    ("=onedrive", "Облако Microsoft.", Some("Пока программа не запущена, файлы не синхронизируются.")),
    ("googledrive", "Облако Google.", Some("Пока программа не запущена, файлы не синхронизируются.")),
    ("dropbox", "Облако Dropbox.", Some("Пока программа не запущена, файлы не синхронизируются.")),
    ("yandexdisk", "Облако Яндекса.", Some("Пока программа не запущена, файлы не синхронизируются.")),
    ("qbittorrent", "Торрент-клиент.", None),
    ("utorrent", "Торрент-клиент.", None),
    ("ccleaner", "Чистка системы.", None),
    ("adobe", "Обновления и фоновые службы Adobe.", None),
    ("jusched", "Проверяет обновления Java.", None),
    ("edgeupdate", "Обновляет браузер Edge.", Some("Вместе с Edge обновляет WebView2, на нём работает часть других программ.")),
    ("googleupdate", "Обновляет Chrome и другие программы Google.", Some("Без него Chrome не будет сам получать обновления безопасности.")),
    ("clicktorun", "Запускает и обновляет Microsoft Office.", Some("Без этой службы Office может не открыться.")),
    ("coworkvm", "Служба приложения Claude.", Some("Без неё часть функций Claude может не работать.")),
    ("npcap", "Проверяет сетевой драйвер Npcap (для анализа сети).", None),
    ("securityhealth", "Значок защиты Windows в трее.", Some("Лучше оставить включённым.")),
    ("kaspersky", "Антивирус.", Some("Без него компьютер останется без этой защиты.")),
    ("=avp", "Антивирус Kaspersky.", Some("Без него компьютер останется без этой защиты.")),
    ("avast", "Антивирус.", Some("Без него компьютер останется без этой защиты.")),
    ("eset", "Антивирус.", Some("Без него компьютер останется без этой защиты.")),
    ("drweb", "Антивирус.", Some("Без него компьютер останется без этой защиты.")),
    ("malwarebytes", "Антивирус.", Some("Без него компьютер останется без этой защиты.")),
    ("\\asus\\", "Компонент ASUS: подсветка, мышь или звук.", None),
];

/// `names`: entry name, exe file name, service id. The folder is compared only by "\\" patterns,
/// so a game inside the Steam folder is not taken for Steam itself.
pub fn matches(pattern: &str, names: &[&str], path: &str) -> bool {
    if pattern.starts_with('\\') {
        return path.to_lowercase().contains(pattern);
    }
    names.iter().any(|n| {
        let n = n.to_lowercase();
        match pattern.strip_prefix('=') {
            Some(p) => n == p,
            None => n.contains(pattern),
        }
    })
}

/// File name without folder and extension.
pub fn stem(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |x| x.0)
}

pub fn lookup(names: &[&str], path: &str) -> Option<(&'static str, Option<&'static str>)> {
    KNOWN.iter().find(|k| matches(k.0, names, path)).map(|k| (k.1, k.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let steam = r"C:\Games\Steam\steam.exe";
        assert!(lookup(&["Steam", stem(steam)], steam).unwrap().0.contains("Магазин"));
        let wall = r"C:\Games\Steam\steamapps\common\wallpaper_engine\wallpaper32.exe";
        assert!(lookup(&["Wallpaper", stem(wall)], wall).unwrap().0.contains("обои"));
        let user = r"C:\Users\discord\x\tool.exe";
        assert!(lookup(&["tool", stem(user)], user).is_none());
        assert!(lookup(&["x"], r"C:\Program Files\ASUS\y.exe").is_some());
        assert_eq!(stem("NZXT CAM Beta.exe"), "NZXT CAM Beta");
    }
}
