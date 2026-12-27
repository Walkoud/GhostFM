//! Traductions de l'interface (et des lignes d'etat des adaptateurs).
//!
//! Langue par defaut : anglais. Langues disponibles : anglais, francais,
//! allemand, espagnol, turc, chinois simplifie, russe.
//!
//! Les textes sont indexes par une cle stable. `tr(key)` utilise la langue
//! courante (globale, reglee au demarrage depuis `settings.json` et modifiee
//! par le selecteur de langue). `t(lang, key)` permet de forcer une langue
//! (tests).

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Fr,
    De,
    Es,
    Tr,
    Zh,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 7] = [
        Lang::En,
        Lang::Fr,
        Lang::De,
        Lang::Es,
        Lang::Tr,
        Lang::Zh,
        Lang::Ru,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::Es => "es",
            Lang::Tr => "tr",
            Lang::Zh => "zh",
            Lang::Ru => "ru",
        }
    }

    /// Nom de la langue dans sa propre langue (pour le selecteur).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::Es => "Español",
            Lang::Tr => "Türkçe",
            Lang::Zh => "简体中文",
            Lang::Ru => "Русский",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.trim().to_ascii_lowercase();
        let short = lower.split(['-', '_']).next().unwrap_or("");
        Lang::ALL.into_iter().find(|lang| lang.code() == short)
    }

    fn index(self) -> usize {
        match self {
            Lang::En => 0,
            Lang::Fr => 1,
            Lang::De => 2,
            Lang::Es => 3,
            Lang::Tr => 4,
            Lang::Zh => 5,
            Lang::Ru => 6,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Fr,
        2 => Lang::De,
        3 => Lang::Es,
        4 => Lang::Tr,
        5 => Lang::Zh,
        6 => Lang::Ru,
        _ => Lang::En,
    }
}

static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn set_lang(lang: Lang) {
    let previous = CURRENT.swap(lang.index() as u8, Ordering::Relaxed);
    if previous != lang.index() as u8 {
        // Previent les adaptateurs (CS2, Valorant) qu'il faut re-traduire
        // leurs textes deja publies.
        EPOCH.fetch_add(1, Ordering::Relaxed);
    }
}

/// Compteur incremente a chaque changement de langue. Les adaptateurs le
/// comparent pour republier leurs libelles dans la nouvelle langue.
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

/// Traduction dans la langue courante.
pub fn tr(key: &str) -> &'static str {
    t(current(), key)
}

/// Traduction dans une langue donnee. Retourne la cle si elle est inconnue
/// (ne devrait jamais arriver : un test verifie toutes les cles utilisees).
pub fn t(lang: Lang, key: &str) -> &'static str {
    match TABLE.iter().find(|(k, _)| *k == key) {
        Some((_, values)) => values[lang.index()],
        None => "",
    }
}

/// Traduction avec remplacement de jetons `{nom}`.
pub fn tr_args(key: &str, args: &[(&str, &str)]) -> String {
    fill(tr(key), args)
}

pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Table des traductions : cle, puis [en, fr, de, es, tr, zh, ru].
#[rustfmt::skip]
static TABLE: &[(&str, [&str; 7])] = &[
    // ----- Interface -----
    ("subtitle", [
        "Silence during the round, tunes back when you're dead. It doesn't judge your aim.",
        "Silence pendant le round, la musique revient quand tu es mort. Et elle ne juge pas ton aim.",
        "Stille während der Runde, Musik zurück, wenn du tot bist. Und sie beurteilt dein Aim nicht.",
        "Silencio durante la ronda, música de vuelta cuando estás muerto. Y no juzga tu puntería.",
        "Tur boyunca sessizlik, öldüğünde müzik geri gelir. Nişanını da yargılamaz.",
        "回合中静音，阵亡后音乐回归。它不会评价你的枪法。",
        "Тишина в раунде, музыка возвращается после смерти. И она не осуждает твой аим.",
    ]),
    ("humor_footer", [
        "Closing the window resumes paused music. GhostFM takes no responsibility for missed clutch rounds.",
        "Fermer la fenêtre relance la musique en pause. GhostFM décline toute responsabilité en cas de clutch raté.",
        "Beim Schließen des Fensters wird pausierte Musik fortgesetzt. GhostFM übernimmt keine Haftung für verpatzte Clutches.",
        "Cerrar la ventana reanuda la música pausada. GhostFM no se responsabiliza de los clutches fallidos.",
        "Pencereyi kapatmak duraklatılmış müziği devam ettirir. Kaçan clutch'lar için GhostFM sorumluluk kabul etmez.",
        "关闭窗口会恢复暂停的音乐。GhostFM 对错过的残局不承担任何责任。",
        "Закрытие окна возобновляет музыку с паузы. GhostFM не несёт ответственности за проигранные клатчи.",
    ]),
    ("automation", [
        "Automation",
        "Automatisation",
        "Automatisierung",
        "Automatización",
        "Otomasyon",
        "自动控制",
        "Автоматизация",
    ]),
    ("state_active", [
        "Active", "Activée", "Aktiv", "Activa", "Açık", "已开启", "Вкл.",
    ]),
    ("state_paused", [
        "Paused", "En pause", "Pausiert", "En pausa", "Kapalı", "已暂停", "Пауза",
    ]),
    ("games", [
        "GAMES", "JEUX", "SPIELE", "JUEGOS", "OYUNLAR", "游戏", "ИГРЫ",
    ]),
    ("enabled", [
        "Enabled", "Actif", "Aktiv", "Activo", "Etkin", "启用", "Вкл.",
    ]),
    ("advanced_button", [
        "Advanced options  (tests, log, CS2 config)",
        "Options avancées  (tests, journal, config CS2)",
        "Erweiterte Optionen  (Tests, Protokoll, CS2-Konfig)",
        "Opciones avanzadas  (pruebas, registro, config CS2)",
        "Gelişmiş seçenekler  (testler, günlük, CS2 ayarı)",
        "高级选项（测试、日志、CS2 配置）",
        "Дополнительно  (тесты, журнал, настройка CS2)",
    ]),
    ("back", [
        "← Back", "← Retour", "← Zurück", "← Volver", "← Geri", "← 返回", "← Назад",
    ]),
    ("footer_close", [
        "Closing the window automatically resumes paused music.",
        "Fermer la fenêtre relance automatiquement la musique mise en pause.",
        "Beim Schließen des Fensters wird pausierte Musik automatisch fortgesetzt.",
        "Cerrar la ventana reanuda automáticamente la música pausada.",
        "Pencereyi kapatmak duraklatılmış müziği otomatik olarak devam ettirir.",
        "关闭窗口会自动恢复暂停的音乐。",
        "Закрытие окна автоматически возобновляет музыку с паузы.",
    ]),
    ("language", [
        "Language", "Langue", "Sprache", "Idioma", "Dil", "语言", "Язык",
    ]),
    ("last_action", [
        "Last action: {text}",
        "Dernière action : {text}",
        "Letzte Aktion: {text}",
        "Última acción: {text}",
        "Son işlem: {text}",
        "上次操作：{text}",
        "Последнее действие: {text}",
    ]),
    ("status_off_h", [
        "Automation paused",
        "Automatisation en pause",
        "Automatisierung pausiert",
        "Automatización en pausa",
        "Otomasyon kapalı",
        "自动控制已暂停",
        "Автоматизация на паузе",
    ]),
    ("status_off_d", [
        "Music is no longer controlled. Turn \"Automation\" back on at the top right to re-enable it.",
        "La musique n'est plus contrôlée. Réactive \"Automatisation\" en haut à droite.",
        "Die Musik wird nicht mehr gesteuert. Aktiviere \"Automatisierung\" oben rechts wieder.",
        "La música ya no se controla. Vuelve a activar \"Automatización\" arriba a la derecha.",
        "Müzik artık kontrol edilmiyor. Yeniden açmak için sağ üstteki \"Otomasyon\" seçeneğini işaretle.",
        "不再控制音乐。请勾选右上角的“自动控制”重新启用。",
        "Музыка больше не контролируется. Включите «Автоматизация» справа вверху.",
    ]),
    ("status_idle_h", [
        "Waiting for a match",
        "En attente d'une partie",
        "Warte auf eine Partie",
        "Esperando una partida",
        "Maç bekleniyor",
        "等待对局",
        "Ожидание матча",
    ]),
    ("status_idle_d", [
        "Launch Valorant or CS2 with music playing: it pauses at the start of the round and comes back when you die. Yes, it has more faith in you than your teammates.",
        "Lance Valorant ou CS2 avec de la musique : elle se coupe au début du round et revient à ta mort. Oui, elle croit plus en toi que tes coéquipiers.",
        "Starte Valorant oder CS2 mit laufender Musik: Sie pausiert zu Rundenbeginn und läuft nach deinem Tod weiter. Ja, sie glaubt mehr an dich als deine Teamkollegen.",
        "Abre Valorant o CS2 con música: se pausa al empezar la ronda y vuelve cuando mueras. Sí, confía más en ti que tus compañeros.",
        "Müzik çalarken Valorant veya CS2'yi başlat: tur başında duraklar ve öldüğünde geri gelir. Evet, takım arkadaşlarından daha çok sana güveniyor.",
        "在有音乐播放时启动 Valorant 或 CS2：回合开始时暂停，阵亡后恢复。没错，它比你的队友更相信你。",
        "Запустите Valorant или CS2 с музыкой: она встанет на паузу в начале раунда и вернётся после вашей смерти. Да, она верит в вас больше, чем ваши сокомандники.",
    ]),
    ("status_round_paused_h", [
        "Music paused",
        "Musique en pause",
        "Musik pausiert",
        "Música en pausa",
        "Müzik duraklatıldı",
        "音乐已暂停",
        "Музыка на паузе",
    ]),
    ("status_round_paused_d", [
        "{game}: round in progress. Music is muted until you die or the round ends. No pressure — just don't whiff.",
        "{game} : round en cours. Musique coupée jusqu'à ta mort ou la fin du round. Pas de pression — rate juste pas ton duel.",
        "{game}: Runde läuft. Musik ist stumm, bis du stirbst oder die Runde endet. Kein Druck — verschieß dein Duell nicht.",
        "{game}: ronda en curso. Música en silencio hasta que mueras o acabe la ronda. Sin presión: solo no falles tu duelo.",
        "{game}: tur devam ediyor. Ölene ya da tur bitene kadar müzik sessiz. Baskı yok — sadece düellonu kaçırma.",
        "{game}：回合进行中。音乐静音直到你阵亡或回合结束。别有压力——对枪别马就行。",
        "{game}: раунд идёт. Музыка молчит, пока вы не погибнете или не кончится раунд. Без давления — просто не слейте дуэль.",
    ]),
    ("status_round_free_h", [
        "Round in progress",
        "Round en cours",
        "Runde läuft",
        "Ronda en curso",
        "Tur devam ediyor",
        "回合进行中",
        "Раунд идёт",
    ]),
    ("status_round_free_d", [
        "{game}: no music was playing at the start of the round.",
        "{game} : aucune musique ne jouait au début du round.",
        "{game}: Zu Rundenbeginn lief keine Musik.",
        "{game}: no había música sonando al empezar la ronda.",
        "{game}: tur başında çalan müzik yoktu.",
        "{game}：回合开始时没有正在播放的音乐。",
        "{game}: в начале раунда музыка не играла.",
    ]),
    ("status_dead_h", [
        "Music resumed",
        "Musique relancée",
        "Musik läuft wieder",
        "Música reanudada",
        "Müzik devam ediyor",
        "音乐已恢复",
        "Музыка возобновлена",
    ]),
    ("status_dead_d", [
        "You died: music is back. Use the free time to think about what you just did.",
        "Tu es mort : la musique reprend. Profite du temps mort pour réfléchir à ce que tu viens de faire.",
        "Du bist gestorben: Die Musik läuft wieder. Nutze die Pause, um über das nachzudenken, was du gerade getan hast.",
        "Has muerto: la música vuelve. Aprovecha el tiempo muerto para pensar en lo que acabas de hacer.",
        "Öldün: müzik geri geldi. Boş zamanında az önce ne yaptığını düşün.",
        "你已阵亡：音乐恢复播放。趁这段时间想想你刚才干了什么。",
        "Вы погибли: музыка вернулась. Используйте паузу, чтобы подумать, что вы только что натворили.",
    ]),
    ("status_end_d", [
        "Round over. Music is back, the scoreboard doesn't lie.",
        "Round terminé. La musique revient, le tableau des scores ne mentira pas.",
        "Runde vorbei. Die Musik läuft wieder, die Anzeigetafel lügt nicht.",
        "Ronda terminada. La música vuelve; el marcador no miente.",
        "Tur bitti. Müzik geri geldi; skor tablosu yalan söylemez.",
        "回合结束。音乐回归，计分板可不会撒谎。",
        "Раунд окончен. Музыка вернулась, а таблица счёта не врёт.",
    ]),
    ("valorant_note", [
        "HUD detection via read-only Windows screen capture (DXGI) + Riot presence. No log reading, no injection. Pause 3 s before the buy phase ends, resume on death or round end. Deathmatch and TDM ignored.",
        "Détection HUD par capture d'écran Windows en lecture seule (DXGI) + présence Riot. Aucun log lu, aucune injection. Pause à 3 s de la fin du buy phase, reprise à la mort ou en fin de round. Deathmatch et TDM ignorés.",
        "HUD-Erkennung per schreibgeschützter Windows-Bildschirmaufnahme (DXGI) + Riot-Präsenz. Keine Logs, keine Injektion. Pause 3 s vor Ende der Kaufphase, Weiterlaufen bei Tod oder Rundenende. Deathmatch und TDM ignoriert.",
        "Detección del HUD mediante captura de pantalla de Windows en solo lectura (DXGI) + presencia de Riot. Sin lectura de logs ni inyección. Pausa 3 s antes de acabar la fase de compra, reanuda al morir o al terminar la ronda. Deathmatch y TDM ignorados.",
        "Salt okunur Windows ekran yakalama (DXGI) + Riot varlığı ile HUD algılama. Günlük okuma ve enjeksiyon yok. Satın alma süresi bitmeden 3 sn önce duraklar, ölünce veya tur bitince devam eder. Deathmatch ve TDM yok sayılır.",
        "通过只读 Windows 屏幕捕获（DXGI）和 Riot 在线状态检测 HUD。不读取日志，不注入。购买阶段结束前 3 秒暂停，阵亡或回合结束时恢复。忽略死斗和团队死斗。",
        "Определение HUD через безопасный снимок экрана Windows (DXGI) + статус Riot. Без чтения логов и без инъекций. Пауза за 3 с до конца фазы закупки, возобновление при смерти или в конце раунда. Deathmatch и TDM игнорируются.",
    ]),
    ("cs2_note", [
        "Game State Integration: the game sends its state to 127.0.0.1:{port}. No log reading, no injection.",
        "Game State Integration : le jeu envoie son état sur 127.0.0.1:{port}. Aucun log lu, aucune injection.",
        "Game State Integration: Das Spiel sendet seinen Status an 127.0.0.1:{port}. Keine Logs, keine Injektion.",
        "Game State Integration: el juego envía su estado a 127.0.0.1:{port}. Sin lectura de logs ni inyección.",
        "Game State Integration: oyun durumunu 127.0.0.1:{port} adresine gönderir. Günlük okuma ve enjeksiyon yok.",
        "Game State Integration：游戏将状态发送到 127.0.0.1:{port}。不读取日志，不注入。",
        "Game State Integration: игра отправляет состояние на 127.0.0.1:{port}. Без чтения логов и без инъекций.",
    ]),
    ("cs2_install", [
        "Install CS2 config",
        "Installer la config CS2",
        "CS2-Konfig installieren",
        "Instalar config CS2",
        "CS2 ayarını kur",
        "安装 CS2 配置",
        "Установить настройку CS2",
    ]),
    ("cs2_copy", [
        "Copy config",
        "Copier la config",
        "Konfig kopieren",
        "Copiar config",
        "Ayarı kopyala",
        "复制配置",
        "Копировать настройку",
    ]),
    ("cs2_copied", [
        "Config copied to clipboard.",
        "Config copiée dans le presse-papiers.",
        "Konfig in die Zwischenablage kopiert.",
        "Config copiada al portapapeles.",
        "Ayar panoya kopyalandı.",
        "配置已复制到剪贴板。",
        "Настройка скопирована в буфер обмена.",
    ]),
    ("cs2_copied_installed_prefix", [
        "Config installed:",
        "Config installée :",
        "Konfig installiert:",
        "Config instalada:",
        "Ayar kuruldu:",
        "配置已安装：",
        "Настройка установлена:",
    ]),
    ("cs2_restart_hint", [
        "Restart CS2 if it was already running so the game loads the config.",
        "Relance CS2 s'il était déjà ouvert pour que le jeu charge la config.",
        "Starte CS2 neu, falls es schon lief, damit das Spiel die Konfig lädt.",
        "Reinicia CS2 si ya estaba abierto para que cargue la config.",
        "CS2 açıksa ayarı yüklemesi için yeniden başlat.",
        "如果 CS2 已打开，请重启游戏以加载配置。",
        "Перезапустите CS2, если он уже был открыт, чтобы игра загрузила настройку.",
    ]),
    ("test_title", [
        "Test without launching a game",
        "Tester sans lancer de jeu",
        "Ohne Spiel testen",
        "Probar sin iniciar un juego",
        "Oyun başlatmadan test et",
        "无需启动游戏即可测试",
        "Проверка без запуска игры",
    ]),
    ("test_sub", [
        "(uses the real Windows media control)",
        "(utilise le vrai contrôle des médias Windows)",
        "(nutzt die echte Windows-Mediensteuerung)",
        "(usa el control multimedia real de Windows)",
        "(gerçek Windows medya denetimini kullanır)",
        "（使用真实的 Windows 媒体控制）",
        "(использует реальное управление медиа Windows)",
    ]),
    ("test_hint", [
        "Play some music (Spotify, YouTube in Chrome, etc.), then click \"Start a round (test)\": the music should pause. Then click \"Death (test)\": it should resume.",
        "Lance une musique (Spotify, YouTube dans Chrome, etc.), puis clique sur \"Démarrer un round (test)\" : la musique doit se mettre en pause. Clique ensuite sur \"Mort (test)\" : elle doit reprendre.",
        "Starte Musik (Spotify, YouTube in Chrome usw.) und klicke auf \"Runde starten (Test)\": Die Musik sollte pausieren. Klicke dann auf \"Tod (Test)\": Sie sollte weiterlaufen.",
        "Pon música (Spotify, YouTube en Chrome, etc.) y pulsa \"Iniciar ronda (prueba)\": la música debe pausarse. Luego pulsa \"Muerte (prueba)\": debe reanudarse.",
        "Bir müzik çal (Spotify, Chrome'da YouTube vb.) ve \"Tur başlat (test)\" düğmesine bas: müzik duraklamalı. Sonra \"Ölüm (test)\" düğmesine bas: müzik devam etmeli.",
        "播放音乐（Spotify、Chrome 里的 YouTube 等），然后点击“开始回合（测试）”：音乐应暂停。再点击“阵亡（测试）”：音乐应恢复。",
        "Включите музыку (Spotify, YouTube в Chrome и т. п.) и нажмите «Начать раунд (тест)»: музыка должна встать на паузу. Затем нажмите «Смерть (тест)»: она должна возобновиться.",
    ]),
    ("test_round", [
        "Start a round (test)",
        "Démarrer un round (test)",
        "Runde starten (Test)",
        "Iniciar ronda (prueba)",
        "Tur başlat (test)",
        "开始回合（测试）",
        "Начать раунд (тест)",
    ]),
    ("test_death", [
        "Death (test)",
        "Mort (test)",
        "Tod (Test)",
        "Muerte (prueba)",
        "Ölüm (test)",
        "阵亡（测试）",
        "Смерть (тест)",
    ]),
    ("test_resume", [
        "Resume all",
        "Tout reprendre",
        "Alles fortsetzen",
        "Reanudar todo",
        "Tümünü devam ettir",
        "全部恢复",
        "Возобновить всё",
    ]),
    ("log_title", [
        "Log", "Journal", "Protokoll", "Registro", "Günlük", "日志", "Журнал",
    ]),
    ("log_empty", [
        "No events yet.",
        "Aucun événement pour le moment.",
        "Noch keine Ereignisse.",
        "Aún no hay eventos.",
        "Henüz olay yok.",
        "暂无事件。",
        "Событий пока нет.",
    ]),
    ("log_footer", [
        "Full log: {path}   |   Closing the window automatically resumes paused music.",
        "Journal complet : {path}   |   Fermer la fenêtre relance automatiquement la musique mise en pause.",
        "Vollständiges Protokoll: {path}   |   Beim Schließen des Fensters wird pausierte Musik automatisch fortgesetzt.",
        "Registro completo: {path}   |   Cerrar la ventana reanuda automáticamente la música pausada.",
        "Tam günlük: {path}   |   Pencereyi kapatmak duraklatılmış müziği otomatik olarak devam ettirir.",
        "完整日志：{path}   |   关闭窗口会自动恢复暂停的音乐。",
        "Полный журнал: {path}   |   Закрытие окна автоматически возобновляет музыку с паузы.",
    ]),
    // ----- Adaptateur Valorant -----
    ("queue_other", [
        "match", "partie", "Partie", "partida", "maç", "对局", "матч",
    ]),
    ("val_disabled_h", [
        "Valorant disabled",
        "Valorant désactivé",
        "Valorant deaktiviert",
        "Valorant desactivado",
        "Valorant kapalı",
        "Valorant 已禁用",
        "Valorant отключён",
    ]),
    ("val_disabled_d", [
        "Tick the Valorant box to re-enable music control.",
        "Coche la case Valorant pour réactiver le contrôle de la musique.",
        "Aktiviere das Kästchen Valorant, um die Musiksteuerung wieder einzuschalten.",
        "Marca la casilla Valorant para reactivar el control de la música.",
        "Müzik kontrolünü yeniden açmak için Valorant kutusunu işaretle.",
        "勾选 Valorant 以重新启用音乐控制。",
        "Отметьте Valorant, чтобы снова включить управление музыкой.",
    ]),
    ("val_wait_h", [
        "Waiting for Valorant",
        "En attente de Valorant",
        "Warte auf Valorant",
        "Esperando a Valorant",
        "Valorant bekleniyor",
        "等待 Valorant",
        "Ожидание Valorant",
    ]),
    ("val_wait_d", [
        "No supported match in progress (game closed, menu, Deathmatch/TDM).",
        "Aucune partie autorisée en cours (jeu fermé, menu, Deathmatch/TDM).",
        "Keine unterstützte Partie läuft (Spiel geschlossen, Menü, Deathmatch/TDM).",
        "No hay ninguna partida compatible en curso (juego cerrado, menú, Deathmatch/TDM).",
        "Desteklenen bir maç yok (oyun kapalı, menü, Deathmatch/TDM).",
        "没有支持的对局正在进行（游戏已关闭、菜单、死斗/团队死斗）。",
        "Нет поддерживаемого матча (игра закрыта, меню, Deathmatch/TDM).",
    ]),
    ("val_unfocused_h", [
        "Valorant: in a match ({queue})",
        "Valorant : en partie ({queue})",
        "Valorant: in einer Partie ({queue})",
        "Valorant: en partida ({queue})",
        "Valorant: maçta ({queue})",
        "Valorant：对局中（{queue}）",
        "Valorant: в матче ({queue})",
    ]),
    ("val_unfocused_d", [
        "Valorant window is not in the foreground: HUD detection paused.",
        "Fenêtre Valorant pas au premier plan : détection HUD en pause.",
        "Das Valorant-Fenster ist nicht im Vordergrund: HUD-Erkennung pausiert.",
        "La ventana de Valorant no está en primer plano: detección del HUD en pausa.",
        "Valorant penceresi ön planda değil: HUD algılama duraklatıldı.",
        "Valorant 窗口不在前台：HUD 检测已暂停。",
        "Окно Valorant не на переднем плане: определение HUD приостановлено.",
    ]),
    ("val_buy_h", [
        "Valorant: buy phase ({queue})",
        "Valorant : buy phase ({queue})",
        "Valorant: Kaufphase ({queue})",
        "Valorant: fase de compra ({queue})",
        "Valorant: satın alma süresi ({queue})",
        "Valorant：购买阶段（{queue}）",
        "Valorant: фаза закупки ({queue})",
    ]),
    ("val_buy_d", [
        "Music playing. Auto-pause with {sec} s left in the buy phase.",
        "La musique joue. Pause automatique à {sec} s de la fin du buy phase.",
        "Musik läuft. Automatische Pause {sec} s vor Ende der Kaufphase.",
        "La música suena. Pausa automática cuando queden {sec} s de la fase de compra.",
        "Müzik çalıyor. Satın alma süresinin bitmesine {sec} sn kala otomatik duraklar.",
        "音乐播放中。购买阶段剩余 {sec} 秒时自动暂停。",
        "Музыка играет. Автопауза за {sec} с до конца фазы закупки.",
    ]),
    ("val_round_h", [
        "Valorant: round in progress ({queue})",
        "Valorant : round en cours ({queue})",
        "Valorant: Runde läuft ({queue})",
        "Valorant: ronda en curso ({queue})",
        "Valorant: tur devam ediyor ({queue})",
        "Valorant：回合进行中（{queue}）",
        "Valorant: раунд идёт ({queue})",
    ]),
    ("val_round_d", [
        "Music paused. It resumes when you die or the round ends.",
        "Musique en pause. Elle reprend à ta mort ou à la fin du round.",
        "Musik pausiert. Sie läuft nach deinem Tod oder am Rundenende weiter.",
        "Música en pausa. Se reanuda al morir o al terminar la ronda.",
        "Müzik duraklatıldı. Öldüğünde veya tur bitince devam eder.",
        "音乐已暂停。阵亡或回合结束时恢复。",
        "Музыка на паузе. Возобновится после вашей смерти или в конце раунда.",
    ]),
    ("val_dead_h", [
        "Valorant: you are dead ({queue})",
        "Valorant : tu es mort ({queue})",
        "Valorant: Du bist tot ({queue})",
        "Valorant: has muerto ({queue})",
        "Valorant: öldün ({queue})",
        "Valorant：你已阵亡（{queue}）",
        "Valorant: вы погибли ({queue})",
    ]),
    ("val_dead_d", [
        "Music resumed. It pauses again next round.",
        "Musique relancée. Elle se remettra en pause au prochain round.",
        "Musik läuft wieder. In der nächsten Runde pausiert sie erneut.",
        "Música reanudada. Se pausará de nuevo en la próxima ronda.",
        "Müzik devam ediyor. Sonraki turda tekrar duracak.",
        "音乐已恢复。下一回合会再次暂停。",
        "Музыка возобновлена. В следующем раунде снова будет пауза.",
    ]),
    ("val_end_h", [
        "Valorant: round over ({queue})",
        "Valorant : fin du round ({queue})",
        "Valorant: Runde vorbei ({queue})",
        "Valorant: ronda terminada ({queue})",
        "Valorant: tur bitti ({queue})",
        "Valorant：回合结束（{queue}）",
        "Valorant: раунд окончен ({queue})",
    ]),
    ("val_end_d", [
        "Music resumed. Waiting for the next buy phase.",
        "Musique relancée. En attente du prochain buy phase.",
        "Musik läuft wieder. Warte auf die nächste Kaufphase.",
        "Música reanudada. Esperando la próxima fase de compra.",
        "Müzik devam ediyor. Sonraki satın alma süresi bekleniyor.",
        "音乐已恢复。等待下一个购买阶段。",
        "Музыка возобновлена. Ожидание следующей фазы закупки.",
    ]),
    ("val_ingame_h", [
        "Valorant: in game ({queue})",
        "Valorant : en jeu ({queue})",
        "Valorant: im Spiel ({queue})",
        "Valorant: en juego ({queue})",
        "Valorant: oyunda ({queue})",
        "Valorant：游戏中（{queue}）",
        "Valorant: в игре ({queue})",
    ]),
    ("val_ingame_d", [
        "Reading the HUD (scoreboard, buy menu or flash can hide the info).",
        "Lecture du HUD en cours (scoreboard, achat ou flash peut masquer l'info).",
        "HUD wird gelesen (Scoreboard, Kaufmenü oder Flash können die Info verdecken).",
        "Leyendo el HUD (la tabla de puntuación, la tienda o un flash pueden ocultar la info).",
        "HUD okunuyor (skor tablosu, satın alma menüsü veya flash bilgiyi gizleyebilir).",
        "正在读取 HUD（计分板、购买菜单或闪光可能遮挡信息）。",
        "Чтение HUD (таблица счёта, меню покупки или флешка могут скрыть информацию).",
    ]),
    ("val_search_d", [
        "Looking for the round state...",
        "Recherche de l'état du round...",
        "Rundenzustand wird gesucht...",
        "Buscando el estado de la ronda...",
        "Tur durumu aranıyor...",
        "正在查找回合状态…",
        "Поиск состояния раунда...",
    ]),
    ("val_error_h", [
        "Valorant: HUD detector unavailable",
        "Valorant : détecteur HUD indisponible",
        "Valorant: HUD-Erkennung nicht verfügbar",
        "Valorant: detector HUD no disponible",
        "Valorant: HUD algılayıcı kullanılamıyor",
        "Valorant：HUD 检测器不可用",
        "Valorant: детектор HUD недоступен",
    ]),
    ("val_error_d", [
        "Could not load detection templates: {error}",
        "Impossible d'initialiser les templates de détection : {error}",
        "Erkennungsvorlagen konnten nicht geladen werden: {error}",
        "No se pudieron cargar las plantillas de detección: {error}",
        "Algılama şablonları yüklenemedi: {error}",
        "无法加载检测模板：{error}",
        "Не удалось загрузить шаблоны определения: {error}",
    ]),
    // ----- Adaptateur CS2 -----
    ("cs2_disabled_h", [
        "CS2 disabled", "CS2 désactivé", "CS2 deaktiviert", "CS2 desactivado", "CS2 kapalı", "CS2 已禁用", "CS2 отключён",
    ]),
    ("cs2_disabled_d", [
        "Tick the CS2 box to re-enable music control.",
        "Coche la case CS2 pour réactiver le contrôle de la musique.",
        "Aktiviere das Kästchen CS2, um die Musiksteuerung wieder einzuschalten.",
        "Marca la casilla CS2 para reactivar el control de la música.",
        "Müzik kontrolünü yeniden açmak için CS2 kutusunu işaretle.",
        "勾选 CS2 以重新启用音乐控制。",
        "Отметьте CS2, чтобы снова включить управление музыкой.",
    ]),
    ("cs2_ready_h", [
        "GSI server ready on 127.0.0.1:{port}",
        "Serveur GSI prêt sur 127.0.0.1:{port}",
        "GSI-Server bereit auf 127.0.0.1:{port}",
        "Servidor GSI listo en 127.0.0.1:{port}",
        "GSI sunucusu 127.0.0.1:{port} üzerinde hazır",
        "GSI 服务器已在 127.0.0.1:{port} 就绪",
        "GSI-сервер готов на 127.0.0.1:{port}",
    ]),
    ("cs2_ready_d", [
        "Waiting for Counter-Strike 2 data...",
        "En attente des données de Counter-Strike 2...",
        "Warte auf Counter-Strike-2-Daten...",
        "Esperando datos de Counter-Strike 2...",
        "Counter-Strike 2 verileri bekleniyor...",
        "等待 Counter-Strike 2 数据…",
        "Ожидание данных Counter-Strike 2...",
    ]),
    ("cs2_wait_h", [
        "Waiting for CS2", "En attente de CS2", "Warte auf CS2", "Esperando a CS2", "CS2 bekleniyor", "等待 CS2", "Ожидание CS2",
    ]),
    ("cs2_wait_d", [
        "No GSI data for {sec} s - the game is closed or in a menu.",
        "Aucune donnée GSI depuis {sec} s - le jeu est fermé ou en menu.",
        "Seit {sec} s keine GSI-Daten - das Spiel ist geschlossen oder im Menü.",
        "Sin datos GSI desde hace {sec} s: el juego está cerrado o en un menú.",
        "{sec} sn'dir GSI verisi yok - oyun kapalı veya menüde.",
        "{sec} 秒内没有 GSI 数据——游戏已关闭或处于菜单。",
        "Нет данных GSI уже {sec} с — игра закрыта или в меню.",
    ]),
    ("cs2_error_h", [
        "GSI server unavailable",
        "Serveur GSI indisponible",
        "GSI-Server nicht verfügbar",
        "Servidor GSI no disponible",
        "GSI sunucusu kullanılamıyor",
        "GSI 服务器不可用",
        "GSI-сервер недоступен",
    ]),
    ("cs2_error_d", [
        "Cannot listen on 127.0.0.1:{port}: {error}",
        "Impossible d'écouter sur 127.0.0.1:{port} : {error}",
        "Kann nicht auf 127.0.0.1:{port} lauschen: {error}",
        "No se puede escuchar en 127.0.0.1:{port}: {error}",
        "127.0.0.1:{port} dinlenemiyor: {error}",
        "无法监听 127.0.0.1:{port}：{error}",
        "Не удаётся прослушивать 127.0.0.1:{port}: {error}",
    ]),
    ("cs2_dead_h", [
        "CS2: you are dead", "CS2 : tu es mort", "CS2: Du bist tot", "CS2: has muerto", "CS2: öldün", "CS2：你已阵亡", "CS2: вы погибли",
    ]),
    ("cs2_dead_d", [
        "{map} - {phase} - music resumed",
        "{map} - {phase} - musique relancée",
        "{map} - {phase} - Musik läuft wieder",
        "{map} - {phase} - música reanudada",
        "{map} - {phase} - müzik devam ediyor",
        "{map} - {phase} - 音乐已恢复",
        "{map} - {phase} - музыка возобновлена",
    ]),
    ("cs2_round_h", [
        "CS2: round in progress", "CS2 : round en cours", "CS2: Runde läuft", "CS2: ronda en curso", "CS2: tur devam ediyor", "CS2：回合进行中", "CS2: раунд идёт",
    ]),
    ("cs2_round_d", [
        "{map} - music paused{hp}",
        "{map} - musique en pause{hp}",
        "{map} - Musik pausiert{hp}",
        "{map} - música en pausa{hp}",
        "{map} - müzik duraklatıldı{hp}",
        "{map} - 音乐已暂停{hp}",
        "{map} - музыка на паузе{hp}",
    ]),
    ("cs2_hp", [
        " - {hp} HP", " - {hp} PV", " - {hp} LP", " - {hp} PS", " - {hp} HP", " - {hp} 生命", " - {hp} HP",
    ]),
    ("cs2_phase_h", [
        "CS2: {phase}", "CS2 : {phase}", "CS2: {phase}", "CS2: {phase}", "CS2: {phase}", "CS2：{phase}", "CS2: {phase}",
    ]),
    ("cs2_phase_d", [
        "{map} - music free",
        "{map} - musique libre",
        "{map} - Musik frei",
        "{map} - música libre",
        "{map} - müzik serbest",
        "{map} - 音乐未暂停",
        "{map} - музыка не на паузе",
    ]),
    ("cs2_menu_h", [
        "CS2: in a menu", "CS2 : dans un menu", "CS2: im Menü", "CS2: en un menú", "CS2: menüde", "CS2：菜单中", "CS2: в меню",
    ]),
    ("cs2_menu_d", [
        "{map} - waiting for a round",
        "{map} - en attente d'un round",
        "{map} - warte auf eine Runde",
        "{map} - esperando una ronda",
        "{map} - tur bekleniyor",
        "{map} - 等待回合",
        "{map} - ожидание раунда",
    ]),
    ("cs2_connected_h", [
        "CS2: connected", "CS2 : connecté", "CS2: verbunden", "CS2: conectado", "CS2: bağlandı", "CS2：已连接", "CS2: подключено",
    ]),
    ("cs2_connected_d", [
        "GSI received - waiting for a round",
        "GSI reçu - en attente d'un round",
        "GSI empfangen - warte auf eine Runde",
        "GSI recibido - esperando una ronda",
        "GSI alındı - tur bekleniyor",
        "已收到 GSI - 等待回合",
        "GSI получен - ожидание раунда",
    ]),
    ("cs2_map_unknown", [
        "unknown map", "carte inconnue", "unbekannte Karte", "mapa desconocido", "bilinmeyen harita", "未知地图", "неизвестная карта",
    ]),
    ("cs2_phase_live", [
        "round live", "round en cours", "Runde läuft", "ronda en curso", "tur devam ediyor", "回合进行中", "раунд идёт",
    ]),
    ("cs2_phase_freezetime", [
        "freeze time", "freeze time", "Freeze Time", "tiempo de congelación", "hazırlık süresi", "准备阶段", "фриз-тайм",
    ]),
    ("cs2_phase_over", [
        "round over", "fin de round", "Runde vorbei", "fin de ronda", "tur bitti", "回合结束", "раунд окончен",
    ]),
    ("cs2_phase_warmup", [
        "warmup", "warmup", "Aufwärmen", "calentamiento", "ısınma", "热身", "разминка",
    ]),
    ("cs2_phase_gameover", [
        "game over", "fin de partie", "Spiel vorbei", "fin de la partida", "oyun bitti", "比赛结束", "конец игры",
    ]),
    ("cs2_phase_halftime", [
        "halftime", "mi-temps", "Halbzeit", "medio tiempo", "devre arası", "半场", "перерыв",
    ]),
    ("cs2_phase_timeout", [
        "technical pause", "pause technique", "technische Pause", "pausa técnica", "teknik mola", "技术暂停", "техническая пауза",
    ]),
    ("cs2_phase_unknown", [
        "unknown phase", "phase inconnue", "unbekannte Phase", "fase desconocida", "bilinmeyen aşama", "未知阶段", "неизвестная фаза",
    ]),
    ("update_title", [
        "Updates", "Mises à jour", "Updates", "Actualizaciones", "Güncellemeler", "更新", "Обновления",
    ]),
    ("update_version", [
        "Installed version: {version}",
        "Version installée : {version}",
        "Installierte Version: {version}",
        "Versión instalada: {version}",
        "Kurulu sürüm: {version}",
        "已安装版本：{version}",
        "Установленная версия: {version}",
    ]),
    ("update_check", [
        "Check for updates", "Rechercher des mises à jour", "Nach Updates suchen", "Buscar actualizaciones",
        "Güncellemeleri denetle", "检查更新", "Проверить обновления",
    ]),
    ("update_checking", [
        "Checking for updates...", "Recherche de mises à jour...", "Suche nach Updates...", "Buscando actualizaciones...",
        "Güncellemeler denetleniyor...", "正在检查更新...", "Проверка обновлений...",
    ]),
    ("update_uptodate", [
        "You're up to date.", "Vous êtes à jour.", "Du bist auf dem neuesten Stand.", "Estás al día.",
        "Güncelsin.", "已是最新版本。", "У вас последняя версия.",
    ]),
    ("update_available", [
        "Update available: v{version}", "Mise à jour disponible : v{version}", "Update verfügbar: v{version}",
        "Actualización disponible: v{version}", "Güncelleme mevcut: v{version}", "有可用更新：v{version}",
        "Доступно обновление: v{version}",
    ]),
    ("update_now", [
        "Update now", "Mettre à jour", "Jetzt aktualisieren", "Actualizar ahora", "Şimdi güncelle", "立即更新", "Обновить",
    ]),
    ("update_downloading", [
        "Downloading update...", "Téléchargement de la mise à jour...", "Update wird heruntergeladen...",
        "Descargando actualización...", "Güncelleme indiriliyor...", "正在下载更新...", "Загрузка обновления...",
    ]),
    ("update_failed", [
        "Update failed: {error}", "Échec de la mise à jour : {error}", "Update fehlgeschlagen: {error}",
        "Error al actualizar: {error}", "Güncelleme başarısız: {error}", "更新失败：{error}", "Ошибка обновления: {error}",
    ]),
    ("update_auto", [
        "Check for updates automatically", "Rechercher les mises à jour automatiquement",
        "Automatisch nach Updates suchen", "Buscar actualizaciones automáticamente",
        "Güncellemeleri otomatik denetle", "自动检查更新", "Проверять обновления автоматически",
    ]),
    ("update_banner", [
        "GhostFM v{version} is out. It installs itself and restarts — your music won't even notice.",
        "GhostFM v{version} est sorti. Il s'installe tout seul et redémarre — ta musique ne remarquera rien.",
        "GhostFM v{version} ist da. Es installiert sich selbst und startet neu — deine Musik merkt nichts davon.",
        "Ha salido GhostFM v{version}. Se instala solo y se reinicia; tu música ni se enterará.",
        "GhostFM v{version} çıktı. Kendini kurup yeniden başlatır — müziğin farkına bile varmaz.",
        "GhostFM v{version} 已发布。它会自动安装并重启——你的音乐甚至不会察觉。",
        "Вышла GhostFM v{version}. Она сама установится и перезапустится — музыка даже не заметит.",
    ]),
    ("update_restarting", [
        "Update ready. GhostFM restarts now...", "Mise à jour prête. GhostFM redémarre...",
        "Update bereit. GhostFM startet jetzt neu...", "Actualización lista. GhostFM se reinicia...",
        "Güncelleme hazır. GhostFM yeniden başlatılıyor...", "更新就绪，GhostFM 正在重启...",
        "Обновление готово. GhostFM перезапускается...",
    ]),
    ("update_release_page", [
        "Release page", "Page de la release", "Release-Seite", "Página de la release", "Sürüm sayfası", "发布页面", "Страница релиза",
    ]),
    ("update_log_available", [
        "Update available: v{version}", "Mise à jour disponible : v{version}", "Update verfügbar: v{version}",
        "Actualización disponible: v{version}", "Güncelleme mevcut: v{version}", "有可用更新：v{version}",
        "Доступно обновление: v{version}",
    ]),
    ("github_button", [
        "GitHub",
        "GitHub",
        "GitHub",
        "GitHub",
        "GitHub",
        "GitHub",
        "GitHub",
    ]),
    ("github_tip", [
        "Open the GhostFM source code on GitHub",
        "Ouvrir le code source de GhostFM sur GitHub",
        "Den GhostFM-Quellcode auf GitHub öffnen",
        "Abrir el código fuente de GhostFM en GitHub",
        "GhostFM kaynak kodunu GitHub'da aç",
        "在 GitHub 上打开 GhostFM 源代码",
        "Открыть исходный код GhostFM на GitHub",
    ]),
];

// ---------------------------------------------------------------------------
// Journal et "derniere action" : le moteur et les adaptateurs produisent leurs
// lignes en francais (le journal technique fait foi), puis l'interface les
// traduit dans la langue courante au moment de les afficher / ecrire.
// ---------------------------------------------------------------------------

/// Traduit une ligne de journal (ou la "derniere action") dans la langue
/// courante. Les parties dynamiques (noms de sessions, erreurs, chemins)
/// restent telles quelles. Une ligne inconnue est renvoyee inchangee.
pub fn localize_log(text: &str) -> String {
    localize_log_in(current(), text)
}

/// Traduit le nom de la source d'une ligne de journal (Moteur, Config, Test).
pub fn localize_source(source: &'static str) -> &'static str {
    localize_source_in(current(), source)
}

pub fn localize_source_in(lang: Lang, source: &'static str) -> &'static str {
    match source {
        "Moteur" => log_entry(lang, "src_engine"),
        "Config" => log_entry(lang, "src_config"),
        "Test" => log_entry(lang, "src_test"),
        other => other,
    }
}

fn log_entry(lang: Lang, key: &str) -> &'static str {
    match LOG_TABLE.iter().find(|(k, _)| *k == key) {
        Some((_, values)) => values[lang.index()],
        None => "",
    }
}

fn log_t(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    fill(log_entry(lang, key), args)
}

/// Traduit une ligne complete (avec suffixes eventuels) dans une langue donnee.
pub fn localize_log_in(lang: Lang, text: &str) -> String {
    if lang == Lang::Fr || text.is_empty() {
        return text.to_string();
    }
    if let Some(translated) = try_localize(lang, text) {
        return translated;
    }
    text.to_string()
}

fn try_localize(lang: Lang, text: &str) -> Option<String> {
    // 1) Suffixe " ({noms})" : "Round started -> music paused (Spotify - ...)".
    if text.ends_with(')') {
        if let Some(idx) = text.rfind(" (") {
            let (base, suffix) = text.split_at(idx);
            if let Some(translated) = localize_core(lang, base) {
                return Some(format!("{translated}{suffix}"));
            }
        }
    }

    // 2) Suffixe " : echec de la reprise : {erreur}".
    const RESUME_FAIL: &str = " : echec de la reprise : ";
    if let Some(idx) = text.find(RESUME_FAIL) {
        let (base, rest) = text.split_at(idx);
        let error = &rest[RESUME_FAIL.len()..];
        if let Some(translated) = localize_core(lang, base) {
            let suffix = log_t(lang, "resume_error", &[("e", error)]);
            return Some(format!("{translated}: {suffix}"));
        }
    }

    // 3) Suffixe " : aucune session retenue n'a pu etre relancee".
    const NONE_RESUMED: &str = " : aucune session retenue n'a pu etre relancee";
    if let Some(base) = text.strip_suffix(NONE_RESUMED) {
        if let Some(translated) = localize_core(lang, base) {
            return Some(format!("{translated}: {}", log_entry(lang, "none_resumed")));
        }
    }

    // 4) Suffixe " : {note du controleur media}".
    for (marker, key) in [
        (" : une autre musique joue deja (", "note_other_music_playing"),
        (" : le lecteur a refuse la reprise (", "note_player_refused_resume"),
    ] {
        if let Some(idx) = text.find(marker) {
            let (base, rest) = text.split_at(idx);
            let tail = &rest[marker.len()..];
            if let Some(list) = tail.strip_suffix(')') {
                if let Some(translated) = localize_core(lang, base) {
                    let note = log_t(lang, key, &[("n", list)]);
                    return Some(format!("{translated}: {note}"));
                }
            }
        }
    }

    // 5) Ligne complete.
    localize_core(lang, text)
}

fn localize_core(lang: Lang, base: &str) -> Option<String> {
    // Messages prefixant un libelle de jeu ("Valorant", "CS2", "Test").
    for game in ["Valorant", "CS2", "Test"] {
        let Some(after_game) = base.strip_prefix(game) else {
            continue;
        };
        if let Some(rest) = after_game.strip_prefix(" : ") {
            let g = [("g", game)];
            let translated = match rest {
                "musique deja en pause" => Some(log_t(lang, "pause_already", &g)),
                "revive / round relance, musique deja en pause" => Some(log_t(lang, "revive_holding", &g)),
                "round lance, aucune musique en lecture" => Some(log_t(lang, "round_started_silent", &g)),
                "aucune musique en lecture" => Some(log_t(lang, "no_music_playing", &g)),
                "mort, musique deja libre" => Some(log_t(lang, "died_already_free", &g)),
                "mort, aucune musique n'etait en pause" => Some(log_t(lang, "died_nothing_paused", &g)),
                "round termine, musique deja libre" => Some(log_t(lang, "round_end_free", &g)),
                "fin du round, aucune musique n'etait en pause" => Some(log_t(lang, "round_end_nothing_paused", &g)),
                "partie quittee" => Some(log_t(lang, "left_game", &g)),
                "partie quittee, aucune musique n'etait en pause" => Some(log_t(lang, "left_game_nothing_paused", &g)),
                "mort -> musique relancee" => Some(log_t(lang, "died_resumed", &g)),
                "fin du round (survivant) -> musique relancee" => Some(log_t(lang, "round_end_resumed", &g)),
                "partie quittee -> musique relancee" => Some(log_t(lang, "left_game_resumed", &g)),
                "round lance -> musique en pause" => Some(log_t(lang, "round_started_paused", &g)),
                "ancienne pause liberee" => Some(log_t(lang, "test_previous_released", &[])),
                other => other
                    .strip_prefix("impossible de mettre la musique en pause : ")
                    .map(|error| log_t(lang, "pause_error", &[("g", game), ("e", error)])),
            };
            if translated.is_some() {
                return translated;
            }
        }
        if after_game == " desactive -> musique relancee" {
            return Some(log_t(lang, "game_disabled_resumed", &[("g", game)]));
        }
        if after_game == " active" {
            return Some(log_t(lang, "game_enabled", &[("g", game)]));
        }
        if after_game == " desactive" {
            return Some(log_t(lang, "game_disabled", &[("g", game)]));
        }
    }

    let exact = match base {
        "Echec de la mise en pause" => Some("pause_failed"),
        "Echec de la reprise" => Some("resume_failed"),
        "Aucune session a relancer" => Some("no_session_to_resume"),
        "Automatisation desactivee -> musique relancee" => Some("automation_off_resumed"),
        "Automatisation desactivee" => Some("automation_off"),
        "Automatisation activee" => Some("automation_on"),
        "Reprise forcee -> musique relancee" => Some("forced_resume_resumed"),
        "Reprise forcee : rien en pause" => Some("forced_resume_nothing"),
        "Reprise forcee : aucune musique n'est en pause" => Some("forced_resume_none_log"),
        "Nettoyage de l'ancien test en cours" => Some("test_cleanup"),
        "Clique d'abord sur \"Demarrer un round (test)\"" => Some("test_click_first"),
        "Fermeture de l'application -> musique relancee" => Some("closing_resumed"),
        "Adaptateur HUD initialise." => Some("hud_adapter_ready"),
        "Surveillance activee." => Some("hud_watch_on"),
        "Surveillance desactivee." => Some("hud_watch_off"),
        "Arret." => Some("stopped"),
        "le lecteur a refuse la pause" => Some("note_pause_refused"),
        "CS2 introuvable. Verifie que Counter-Strike 2 est installe dans Steam, ou copie la config a la main dans ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\." => {
            Some("err_cs2_not_found")
        }
        _ => None,
    };
    if let Some(key) = exact {
        return Some(log_entry(lang, key).to_string());
    }

    // Debuts de ligne avec une valeur dynamique.
    for (prefix, key, placeholder) in [
        ("Pause : ", "paused_names", "n"),
        ("Reprise : ", "resume_names", "n"),
        ("Parametres non sauvegardes : ", "settings_not_saved", "e"),
        ("Payload GSI illisible : ", "gsi_payload_unreadable", "e"),
        ("Serveur GSI : ", "gsi_server_error", "e"),
        ("Initialisation du detecteur HUD impossible : ", "hud_init_error", "e"),
        ("Capture HUD impossible : ", "hud_capture_failed", "e"),
        ("Capture HUD interrompue : ", "hud_capture_interrupted", "e"),
    ] {
        if let Some(value) = base.strip_prefix(prefix) {
            return Some(log_t(lang, key, &[(placeholder, value)]));
        }
    }

    if let Some(rest) = base.strip_prefix("Demarre. Valorant: ") {
        // "Demarre. Valorant: {actif|inactif}, CS2: {..}, automatisation: {..}"
        let parts: Vec<&str> = rest.split(", ").collect();
        if parts.len() == 3 {
            if let (Some(cs2), Some(auto)) = (
                parts[1].strip_prefix("CS2: "),
                parts[2].strip_prefix("automatisation: "),
            ) {
                let state_word = |value: &str, on: &str, off: &str| -> String {
                    match value {
                        "actif" | "activee" => on.to_string(),
                        "inactif" | "desactivee" => off.to_string(),
                        other => other.to_string(),
                    }
                };
                let v = state_word(parts[0], log_entry(lang, "word_on"), log_entry(lang, "word_off"));
                let c = state_word(cs2, log_entry(lang, "word_on"), log_entry(lang, "word_off"));
                let a = state_word(auto, log_entry(lang, "word_on_f"), log_entry(lang, "word_off_f"));
                return Some(log_t(lang, "startup", &[("v", &v), ("c", &c), ("a", &a)]));
            }
        }
    }

    if let Some(rest) = base.strip_prefix("Serveur GSI en ecoute sur http://127.0.0.1:") {
        if let Some(port) = rest.strip_suffix('/') {
            return Some(log_t(lang, "gsi_listening", &[("p", port)]));
        }
    }
    if let Some(rest) = base.strip_prefix("Impossible d'ecouter sur 127.0.0.1:") {
        if let Some((port, error)) = rest.split_once(" : ") {
            return Some(log_t(lang, "gsi_listen_failed", &[("p", port), ("e", error)]));
        }
    }
    if let Some(rest) = base.strip_prefix("Ecriture impossible dans ") {
        if let Some((path, error)) = rest.split_once(" : ") {
            return Some(log_t(lang, "err_write_failed", &[("p", path), ("e", error)]));
        }
    }
    if let Some(error) = base.strip_suffix(" - nouvel essai automatique.") {
        return Some(log_t(lang, "retry_auto", &[("e", error)]));
    }
    None
}

/// Table des traductions du journal : cle, puis [en, fr, de, es, tr, zh, ru].
#[rustfmt::skip]
static LOG_TABLE: &[(&str, [&str; 7])] = &[
    ("src_engine", ["Engine", "Moteur", "Engine", "Motor", "Motor", "引擎", "Движок"]),
    ("src_config", ["Config", "Config", "Konfig", "Config", "Yapılandırma", "配置", "Конфиг"]),
    ("src_test", ["Test", "Test", "Test", "Test", "Test", "测试", "Тест"]),
    ("word_on", ["enabled", "actif", "aktiv", "activo", "etkin", "启用", "вкл"]),
    ("word_off", ["disabled", "inactif", "inaktiv", "inactivo", "devre dışı", "停用", "выкл"]),
    ("word_on_f", ["enabled", "activee", "aktiviert", "activada", "açık", "已开启", "включена"]),
    ("word_off_f", ["disabled", "desactivee", "deaktiviert", "desactivada", "kapalı", "已关闭", "отключена"]),
    ("pause_already", [
        "{g}: music already paused",
        "{g} : musique deja en pause",
        "{g}: Musik bereits pausiert",
        "{g}: música ya en pausa",
        "{g}: müzik zaten duraklatılmış",
        "{g}：音乐已处于暂停状态",
        "{g}: музыка уже на паузе",
    ]),
    ("revive_holding", [
        "{g}: revive / round restarted, music already paused",
        "{g} : revive / round relance, musique deja en pause",
        "{g}: Revive / Runde neu gestartet, Musik bereits pausiert",
        "{g}: revivido / ronda reiniciada, música ya en pausa",
        "{g}: canlandırma / tur yeniden başladı, müzik zaten duraklatılmış",
        "{g}：复活 / 回合重开，音乐已暂停",
        "{g}: ревайв / раунд перезапущен, музыка уже на паузе",
    ]),
    ("paused_names", [
        "Paused: {n}",
        "Pause : {n}",
        "Pausiert: {n}",
        "Pausado: {n}",
        "Duraklatıldı: {n}",
        "已暂停：{n}",
        "Пауза: {n}",
    ]),
    ("round_started_paused", [
        "{g}: round started -> music paused",
        "{g} : round lance -> musique en pause",
        "{g}: Runde gestartet -> Musik pausiert",
        "{g}: ronda iniciada -> música en pausa",
        "{g}: tur başladı -> müzik duraklatıldı",
        "{g}：回合开始 -> 音乐已暂停",
        "{g}: раунд начался -> музыка на паузе",
    ]),
    ("no_music_playing", [
        "{g}: no music playing",
        "{g} : aucune musique en lecture",
        "{g}: keine Musik läuft",
        "{g}: no se está reproduciendo música",
        "{g}: çalan müzik yok",
        "{g}：没有正在播放的音乐",
        "{g}: музыка не играет",
    ]),
    ("round_started_silent", [
        "{g}: round started, no music playing",
        "{g} : round lance, aucune musique en lecture",
        "{g}: Runde gestartet, keine Musik läuft",
        "{g}: ronda iniciada, no se reproduce música",
        "{g}: tur başladı, çalan müzik yok",
        "{g}：回合开始，没有正在播放的音乐",
        "{g}: раунд начался, музыка не играет",
    ]),
    ("pause_failed", [
        "Pause failed",
        "Echec de la mise en pause",
        "Pausieren fehlgeschlagen",
        "Error al pausar",
        "Duraklatma başarısız",
        "暂停失败",
        "Не удалось поставить на паузу",
    ]),
    ("pause_error", [
        "{g}: couldn't pause the music: {e}",
        "{g} : impossible de mettre la musique en pause : {e}",
        "{g}: Musik konnte nicht pausiert werden: {e}",
        "{g}: no se pudo pausar la música: {e}",
        "{g}: müzik duraklatılamadı: {e}",
        "{g}：无法暂停音乐：{e}",
        "{g}: не удалось поставить музыку на паузу: {e}",
    ]),
    ("died_resumed", [
        "{g}: died -> music resumed",
        "{g} : mort -> musique relancee",
        "{g}: gestorben -> Musik läuft wieder",
        "{g}: has muerto -> música reanudada",
        "{g}: öldün -> müzik devam etti",
        "{g}：阵亡 -> 音乐已恢复",
        "{g}: смерть -> музыка возобновлена",
    ]),
    ("round_end_resumed", [
        "{g}: round over (survived) -> music resumed",
        "{g} : fin du round (survivant) -> musique relancee",
        "{g}: Runde vorbei (überlebt) -> Musik läuft wieder",
        "{g}: fin de la ronda (sobreviviste) -> música reanudada",
        "{g}: tur bitti (hayatta kaldın) -> müzik devam etti",
        "{g}：回合结束（存活）-> 音乐已恢复",
        "{g}: конец раунда (выжил) -> музыка возобновлена",
    ]),
    ("left_game_resumed", [
        "{g}: left the match -> music resumed",
        "{g} : partie quittee -> musique relancee",
        "{g}: Spiel verlassen -> Musik läuft wieder",
        "{g}: partida abandonada -> música reanudada",
        "{g}: maçtan çıkıldı -> müzik devam etti",
        "{g}：退出对局 -> 音乐已恢复",
        "{g}: выход из матча -> музыка возобновлена",
    ]),
    ("died_already_free", [
        "{g}: died, music already playing",
        "{g} : mort, musique deja libre",
        "{g}: gestorben, Musik läuft bereits",
        "{g}: has muerto, la música ya estaba libre",
        "{g}: öldün, müzik zaten serbest",
        "{g}：阵亡，音乐本就未暂停",
        "{g}: смерть, музыка уже играет",
    ]),
    ("died_nothing_paused", [
        "{g}: died, no music was paused",
        "{g} : mort, aucune musique n'etait en pause",
        "{g}: gestorben, keine Musik war pausiert",
        "{g}: has muerto, no había música en pausa",
        "{g}: öldün, duraklatılmış müzik yoktu",
        "{g}：阵亡，之前没有暂停的音乐",
        "{g}: смерть, музыка не была на паузе",
    ]),
    ("round_end_free", [
        "{g}: round over, music already playing",
        "{g} : round termine, musique deja libre",
        "{g}: Runde vorbei, Musik läuft bereits",
        "{g}: ronda terminada, la música ya estaba libre",
        "{g}: tur bitti, müzik zaten serbest",
        "{g}：回合结束，音乐本就未暂停",
        "{g}: раунд окончен, музыка уже играет",
    ]),
    ("round_end_nothing_paused", [
        "{g}: round over, no music was paused",
        "{g} : fin du round, aucune musique n'etait en pause",
        "{g}: Runde vorbei, keine Musik war pausiert",
        "{g}: fin de la ronda, no había música en pausa",
        "{g}: tur bitti, duraklatılmış müzik yoktu",
        "{g}：回合结束，之前没有暂停的音乐",
        "{g}: конец раунда, музыка не была на паузе",
    ]),
    ("left_game", [
        "{g}: left the match",
        "{g} : partie quittee",
        "{g}: Spiel verlassen",
        "{g}: partida abandonada",
        "{g}: maçtan çıkıldı",
        "{g}：退出对局",
        "{g}: выход из матча",
    ]),
    ("left_game_nothing_paused", [
        "{g}: left the match, no music was paused",
        "{g} : partie quittee, aucune musique n'etait en pause",
        "{g}: Spiel verlassen, keine Musik war pausiert",
        "{g}: partida abandonada, no había música en pausa",
        "{g}: maçtan çıkıldı, duraklatılmış müzik yoktu",
        "{g}：退出对局，之前没有暂停的音乐",
        "{g}: выход из матча, музыка не была на паузе",
    ]),
    ("resume_names", [
        "Resumed: {n}",
        "Reprise : {n}",
        "Fortgesetzt: {n}",
        "Reanudado: {n}",
        "Devam etti: {n}",
        "已恢复：{n}",
        "Возобновлено: {n}",
    ]),
    ("resume_failed", [
        "Resume failed",
        "Echec de la reprise",
        "Fortsetzen fehlgeschlagen",
        "Error al reanudar",
        "Devam ettirme başarısız",
        "恢复失败",
        "Не удалось возобновить",
    ]),
    ("no_session_to_resume", [
        "No session to resume",
        "Aucune session a relancer",
        "Keine Sitzung zum Fortsetzen",
        "No hay sesión que reanudar",
        "Devam ettirilecek oturum yok",
        "没有可恢复的会话",
        "Нет сессии для возобновления",
    ]),
    ("resume_error", [
        "resume failed: {e}",
        "echec de la reprise : {e}",
        "Fortsetzen fehlgeschlagen: {e}",
        "error al reanudar: {e}",
        "devam ettirme başarısız: {e}",
        "恢复失败：{e}",
        "ошибка возобновления: {e}",
    ]),
    ("none_resumed", [
        "none of the held sessions could be resumed",
        "aucune session retenue n'a pu etre relancee",
        "keine der gemerkten Sitzungen konnte fortgesetzt werden",
        "no se pudo reanudar ninguna de las sesiones retenidas",
        "tutulan oturumların hiçbiri devam ettirilemedi",
        "未能恢复任何已保留的会话",
        "ни одну из сохранённых сессий не удалось возобновить",
    ]),
    ("game_disabled_resumed", [
        "{g} disabled -> music resumed",
        "{g} desactive -> musique relancee",
        "{g} deaktiviert -> Musik läuft wieder",
        "{g} desactivado -> música reanudada",
        "{g} devre dışı -> müzik devam etti",
        "{g} 已停用 -> 音乐已恢复",
        "{g} отключён -> музыка возобновлена",
    ]),
    ("automation_off_resumed", [
        "Automation disabled -> music resumed",
        "Automatisation desactivee -> musique relancee",
        "Automatisierung deaktiviert -> Musik läuft wieder",
        "Automatización desactivada -> música reanudada",
        "Otomasyon kapatıldı -> müzik devam etti",
        "自动控制已关闭 -> 音乐已恢复",
        "Автоматизация отключена -> музыка возобновлена",
    ]),
    ("automation_off", [
        "Automation disabled",
        "Automatisation desactivee",
        "Automatisierung deaktiviert",
        "Automatización desactivada",
        "Otomasyon kapatıldı",
        "自动控制已关闭",
        "Автоматизация отключена",
    ]),
    ("automation_on", [
        "Automation enabled",
        "Automatisation activee",
        "Automatisierung aktiviert",
        "Automatización activada",
        "Otomasyon açıldı",
        "自动控制已开启",
        "Автоматизация включена",
    ]),
    ("game_enabled", [
        "{g} enabled",
        "{g} active",
        "{g} aktiviert",
        "{g} activado",
        "{g} etkinleştirildi",
        "{g} 已启用",
        "{g} включён",
    ]),
    ("game_disabled", [
        "{g} disabled",
        "{g} desactive",
        "{g} deaktiviert",
        "{g} desactivado",
        "{g} devre dışı",
        "{g} 已停用",
        "{g} отключён",
    ]),
    ("forced_resume_resumed", [
        "Forced resume -> music resumed",
        "Reprise forcee -> musique relancee",
        "Erzwungenes Fortsetzen -> Musik läuft wieder",
        "Reanudación forzada -> música reanudada",
        "Zorla devam -> müzik devam etti",
        "强制恢复 -> 音乐已恢复",
        "Принудительное возобновление -> музыка возобновлена",
    ]),
    ("forced_resume_nothing", [
        "Forced resume: nothing was paused",
        "Reprise forcee : rien en pause",
        "Erzwungenes Fortsetzen: nichts war pausiert",
        "Reanudación forzada: nada estaba en pausa",
        "Zorla devam: duraklatılmış bir şey yok",
        "强制恢复：没有暂停的内容",
        "Принудительное возобновление: ничего не на паузе",
    ]),
    ("forced_resume_none_log", [
        "Forced resume: no music is paused",
        "Reprise forcee : aucune musique n'est en pause",
        "Erzwungenes Fortsetzen: keine Musik ist pausiert",
        "Reanudación forzada: no hay música en pausa",
        "Zorla devam: duraklatılmış müzik yok",
        "强制恢复：没有暂停的音乐",
        "Принудительное возобновление: музыка не на паузе",
    ]),
    ("test_cleanup", [
        "Cleaning up the previous test",
        "Nettoyage de l'ancien test en cours",
        "Vorheriger Test wird aufgeräumt",
        "Limpiando la prueba anterior",
        "Önceki test temizleniyor",
        "正在清理上一次的测试",
        "Очистка предыдущего теста",
    ]),
    ("test_previous_released", [
        "Test: previous pause released",
        "Test : ancienne pause liberee",
        "Test: vorherige Pause aufgehoben",
        "Prueba: pausa anterior liberada",
        "Test: önceki duraklatma serbest bırakıldı",
        "测试：已解除之前的暂停",
        "Тест: предыдущая пауза снята",
    ]),
    ("test_click_first", [
        "Click \"Start a round (test)\" first",
        "Clique d'abord sur \"Demarrer un round (test)\"",
        "Klicke zuerst auf \"Runde starten (Test)\"",
        "Haz clic primero en \"Iniciar una ronda (prueba)\"",
        "Önce \"Tur başlat (test)\" düğmesine tıkla",
        "请先点击“开始回合（测试）”",
        "Сначала нажмите «Начать раунд (тест)»",
    ]),
    ("closing_resumed", [
        "Closing the app -> music resumed",
        "Fermeture de l'application -> musique relancee",
        "App wird geschlossen -> Musik läuft wieder",
        "Cerrando la aplicación -> música reanudada",
        "Uygulama kapanıyor -> müzik devam etti",
        "正在关闭应用 -> 音乐已恢复",
        "Закрытие приложения -> музыка возобновлена",
    ]),
    ("startup", [
        "Started. Valorant: {v}, CS2: {c}, automation: {a}",
        "Demarre. Valorant: {v}, CS2: {c}, automatisation: {a}",
        "Gestartet. Valorant: {v}, CS2: {c}, Automatisierung: {a}",
        "Iniciado. Valorant: {v}, CS2: {c}, automatización: {a}",
        "Başlatıldı. Valorant: {v}, CS2: {c}, otomasyon: {a}",
        "已启动。Valorant：{v}，CS2：{c}，自动控制：{a}",
        "Запуск. Valorant: {v}, CS2: {c}, автоматизация: {a}",
    ]),
    ("settings_not_saved", [
        "Settings not saved: {e}",
        "Parametres non sauvegardes : {e}",
        "Einstellungen nicht gespeichert: {e}",
        "Ajustes no guardados: {e}",
        "Ayarlar kaydedilemedi: {e}",
        "设置未保存：{e}",
        "Настройки не сохранены: {e}",
    ]),
    ("stopped", ["Stopped.", "Arret.", "Beendet.", "Detenido.", "Durduruldu.", "已停止。", "Остановлено."]),
    ("gsi_payload_unreadable", [
        "Unreadable GSI payload: {e}",
        "Payload GSI illisible : {e}",
        "GSI-Payload nicht lesbar: {e}",
        "Payload GSI ilegible: {e}",
        "GSI verisi okunamadı: {e}",
        "GSI 数据无法解析：{e}",
        "Не удалось прочитать GSI-данные: {e}",
    ]),
    ("gsi_server_error", [
        "GSI server: {e}",
        "Serveur GSI : {e}",
        "GSI-Server: {e}",
        "Servidor GSI: {e}",
        "GSI sunucusu: {e}",
        "GSI 服务器：{e}",
        "GSI-сервер: {e}",
    ]),
    ("gsi_listen_failed", [
        "Can't listen on 127.0.0.1:{p}: {e}",
        "Impossible d'ecouter sur 127.0.0.1:{p} : {e}",
        "Kann nicht auf 127.0.0.1:{p} lauschen: {e}",
        "No se puede escuchar en 127.0.0.1:{p}: {e}",
        "127.0.0.1:{p} dinlenemiyor: {e}",
        "无法监听 127.0.0.1:{p}：{e}",
        "Не удалось открыть 127.0.0.1:{p}: {e}",
    ]),
    ("gsi_listening", [
        "GSI server listening on http://127.0.0.1:{p}/",
        "Serveur GSI en ecoute sur http://127.0.0.1:{p}/",
        "GSI-Server lauscht auf http://127.0.0.1:{p}/",
        "Servidor GSI escuchando en http://127.0.0.1:{p}/",
        "GSI sunucusu http://127.0.0.1:{p}/ adresinde dinliyor",
        "GSI 服务器正在监听 http://127.0.0.1:{p}/",
        "GSI-сервер слушает http://127.0.0.1:{p}/",
    ]),
    ("hud_init_error", [
        "Couldn't initialize the HUD detector: {e}",
        "Initialisation du detecteur HUD impossible : {e}",
        "HUD-Erkennung konnte nicht initialisiert werden: {e}",
        "No se pudo inicializar el detector del HUD: {e}",
        "HUD algılayıcı başlatılamadı: {e}",
        "无法初始化 HUD 检测器：{e}",
        "Не удалось инициализировать детектор HUD: {e}",
    ]),
    ("hud_adapter_ready", [
        "HUD adapter initialized.",
        "Adaptateur HUD initialise.",
        "HUD-Adapter initialisiert.",
        "Adaptador HUD inicializado.",
        "HUD bağdaştırıcısı başlatıldı.",
        "HUD 适配器已初始化。",
        "HUD-адаптер инициализирован.",
    ]),
    ("hud_watch_on", [
        "Monitoring enabled.",
        "Surveillance activee.",
        "Überwachung aktiviert.",
        "Vigilancia activada.",
        "İzleme etkinleştirildi.",
        "监控已开启。",
        "Отслеживание включено.",
    ]),
    ("hud_watch_off", [
        "Monitoring disabled.",
        "Surveillance desactivee.",
        "Überwachung deaktiviert.",
        "Vigilancia desactivada.",
        "İzleme kapatıldı.",
        "监控已关闭。",
        "Отслеживание отключено.",
    ]),
    ("hud_capture_failed", [
        "HUD capture failed: {e}",
        "Capture HUD impossible : {e}",
        "HUD-Aufnahme fehlgeschlagen: {e}",
        "Captura del HUD fallida: {e}",
        "HUD yakalama başarısız: {e}",
        "HUD 截取失败：{e}",
        "Не удалось захватить HUD: {e}",
    ]),
    ("hud_capture_interrupted", [
        "HUD capture interrupted: {e}",
        "Capture HUD interrompue : {e}",
        "HUD-Aufnahme unterbrochen: {e}",
        "Captura del HUD interrumpida: {e}",
        "HUD yakalama kesildi: {e}",
        "HUD 截取中断：{e}",
        "Захват HUD прерван: {e}",
    ]),
    ("retry_auto", [
        "{e} - retrying automatically.",
        "{e} - nouvel essai automatique.",
        "{e} - neuer Versuch läuft automatisch.",
        "{e} - reintentando automáticamente.",
        "{e} - otomatik olarak yeniden denenecek.",
        "{e} - 正在自动重试。",
        "{e} - автоматическая повторная попытка.",
    ]),
    ("note_other_music_playing", [
        "another music is already playing ({n})",
        "une autre musique joue deja ({n})",
        "es läuft bereits andere Musik ({n})",
        "ya se está reproduciendo otra música ({n})",
        "zaten başka bir müzik çalıyor ({n})",
        "已有其他音乐在播放（{n}）",
        "уже играет другая музыка ({n})",
    ]),
    ("note_player_refused_resume", [
        "the player refused to resume ({e})",
        "le lecteur a refuse la reprise ({e})",
        "der Player hat das Fortsetzen abgelehnt ({e})",
        "el reproductor rechazó la reanudación ({e})",
        "oynatıcı devam ettirmeyi reddetti ({e})",
        "播放器拒绝恢复（{e}）",
        "плеер отказался возобновлять воспроизведение ({e})",
    ]),
    ("note_pause_refused", [
        "the player refused to pause",
        "le lecteur a refuse la pause",
        "der Player hat das Pausieren abgelehnt",
        "el reproductor rechazó la pausa",
        "oynatıcı duraklatmayı reddetti",
        "播放器拒绝暂停",
        "плеер отказался ставить на паузу",
    ]),
    ("err_cs2_not_found", [
        "CS2 not found. Check that Counter-Strike 2 is installed in Steam, or copy the config by hand into ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\.",
        "CS2 introuvable. Verifie que Counter-Strike 2 est installe dans Steam, ou copie la config a la main dans ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\.",
        "CS2 nicht gefunden. Prüfe, ob Counter-Strike 2 in Steam installiert ist, oder kopiere die Konfig von Hand nach ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\.",
        "CS2 no encontrado. Comprueba que Counter-Strike 2 está instalado en Steam o copia la configuración a mano en ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\.",
        "CS2 bulunamadı. Counter-Strike 2'nin Steam'de kurulu olduğundan emin ol ya da ayarı elle ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\ klasörüne kopyala.",
        "未找到 CS2。请确认 Counter-Strike 2 已通过 Steam 安装，或手动将配置复制到 ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\。",
        "CS2 не найден. Проверьте, что Counter-Strike 2 установлен в Steam, или скопируйте конфиг вручную в ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\.",
    ]),
    ("err_write_failed", [
        "Couldn't write to {p}: {e}",
        "Ecriture impossible dans {p} : {e}",
        "Schreiben in {p} nicht möglich: {e}",
        "No se pudo escribir en {p}: {e}",
        "{p} konumuna yazılamadı: {e}",
        "无法写入 {p}：{e}",
        "Не удалось записать в {p}: {e}",
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn placeholders(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('}') else { break };
            out.push(after[..end].to_string());
            rest = &after[end + 1..];
        }
        out.sort();
        out.dedup();
        out
    }

    #[test]
    fn table_has_unique_keys_and_all_languages() {
        let mut seen = HashSet::new();
        for (key, values) in TABLE {
            assert!(seen.insert(*key), "cle dupliquee : {key}");
            for (index, value) in values.iter().enumerate() {
                assert!(
                    !value.trim().is_empty(),
                    "traduction vide pour '{key}' langue index {index}"
                );
            }
        }
        assert!(TABLE.len() >= 80, "table de traductions trop petite");
    }

    #[test]
    fn every_language_keeps_the_same_placeholders_as_english() {
        for (key, values) in TABLE {
            let reference = placeholders(values[0]);
            for (lang, value) in Lang::ALL.iter().zip(values.iter()).skip(1) {
                assert_eq!(
                    placeholders(value),
                    reference,
                    "jetons differents pour '{key}' en {:?}",
                    lang
                );
            }
        }
    }

    #[test]
    fn lang_codes_and_names_roundtrip() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
            assert!(!lang.native_name().is_empty());
        }
        assert_eq!(Lang::from_code("fr-FR"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("ZH_cn"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("ru"), Some(Lang::Ru));
        assert_eq!(Lang::from_code("xx"), None);
    }

    #[test]
    fn default_language_is_english_and_lookup_works_in_every_language() {
        let lang = Lang::default();
        assert_eq!(lang, Lang::En);
        assert_eq!(t(Lang::En, "automation"), "Automation");
        assert_eq!(t(Lang::Fr, "automation"), "Automatisation");
        assert_eq!(t(Lang::De, "automation"), "Automatisierung");
        assert_eq!(t(Lang::Es, "automation"), "Automatización");
        assert_eq!(t(Lang::Tr, "automation"), "Otomasyon");
        assert_eq!(t(Lang::Zh, "automation"), "自动控制");
        assert_eq!(t(Lang::Ru, "automation"), "Автоматизация");
    }

    #[test]
    fn placeholders_are_replaced() {
        let text = fill("Round in progress ({queue})", &[("queue", "Competitive")]);
        assert_eq!(text, "Round in progress (Competitive)");
        set_lang(Lang::Fr);
        assert_eq!(tr("back"), "← Retour");
        set_lang(Lang::En);
    }

    #[test]
    fn unknown_key_is_empty_not_panic() {
        assert_eq!(t(Lang::En, "cle_qui_nexiste_pas"), "");
    }

    #[test]
    fn every_key_used_in_the_source_exists_in_the_table() {
        fn keys_in(source: &str, out: &mut Vec<String>) {
            for needle in ["tr(\"", "tr_args(\"", "t(lang, \"", "t(current(), \""] {
                let mut rest = source;
                while let Some(pos) = rest.find(needle) {
                    // Ignorer les faux positifs du genre `set_text("`.
                    let preceded_by_ident = rest[..pos]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                    let after = &rest[pos + needle.len()..];
                    if !preceded_by_ident {
                        if let Some(end) = after.find('"') {
                            let key = &after[..end];
                            if !key.is_empty()
                                && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                            {
                                out.push(key.to_string());
                            }
                        }
                    }
                    rest = after;
                }
            }
        }
        let sources = [
            ("app.rs", include_str!("app.rs")),
            ("games/cs2.rs", include_str!("games/cs2.rs")),
            ("games/valorant.rs", include_str!("games/valorant.rs")),
            ("diagnostics.rs", include_str!("diagnostics.rs")),
        ];
        let mut total = 0;
        for (name, source) in sources {
            let mut keys = Vec::new();
            keys_in(source, &mut keys);
            for key in keys {
                total += 1;
                assert!(
                    !t(Lang::En, &key).is_empty(),
                    "cle i18n utilisee dans {name} mais absente de la table : {key}"
                );
            }
        }
        assert!(total >= 40, "trop peu de cles scannees ({total})");
    }

    #[test]
    fn language_epoch_changes_only_when_language_changes() {
        set_lang(Lang::En);
        let e0 = epoch();
        set_lang(Lang::En);
        assert_eq!(epoch(), e0, "meme langue : pas de changement d'epoch");
        set_lang(Lang::Fr);
        assert!(epoch() > e0);
        let e1 = epoch();
        set_lang(Lang::En);
        assert!(epoch() > e1);
    }

    #[test]
    fn log_table_has_unique_keys_and_same_placeholders() {
        let mut seen = HashSet::new();
        for (key, values) in LOG_TABLE {
            assert!(seen.insert(*key), "cle de journal dupliquee : {key}");
            for (index, value) in values.iter().enumerate() {
                assert!(
                    !value.trim().is_empty(),
                    "traduction de journal vide pour '{key}' langue index {index}"
                );
            }
            let reference = placeholders(values[0]);
            for (lang, value) in Lang::ALL.iter().zip(values.iter()).skip(1) {
                assert_eq!(
                    placeholders(value),
                    reference,
                    "jetons differents pour le journal '{key}' en {lang:?}"
                );
            }
        }
        assert!(LOG_TABLE.len() >= 50, "table de journal trop petite");
    }

    #[test]
    fn log_lines_are_localized_and_keep_dynamic_parts() {
        // Francais : texte d'origine inchange.
        assert_eq!(
            localize_log_in(Lang::Fr, "Valorant : round lance -> musique en pause (Spotify - Song)"),
            "Valorant : round lance -> musique en pause (Spotify - Song)"
        );
        // Anglais : phrases completes + parties dynamiques conservees.
        assert_eq!(
            localize_log_in(Lang::En, "Pause : Spotify - Song"),
            "Paused: Spotify - Song"
        );
        assert_eq!(
            localize_log_in(Lang::En, "Valorant : round lance -> musique en pause (Spotify - Song)"),
            "Valorant: round started -> music paused (Spotify - Song)"
        );
        assert_eq!(
            localize_log_in(Lang::En, "CS2 : mort -> musique relancee (Spotify - Song)"),
            "CS2: died -> music resumed (Spotify - Song)"
        );
        assert_eq!(
            localize_log_in(
                Lang::En,
                "CS2 : mort -> musique relancee : une autre musique joue deja (Chrome)"
            ),
            "CS2: died -> music resumed: another music is already playing (Chrome)"
        );
        assert_eq!(
            localize_log_in(Lang::En, "CS2 : mort -> musique relancee : aucune session retenue n'a pu etre relancee"),
            "CS2: died -> music resumed: none of the held sessions could be resumed"
        );
        assert_eq!(
            localize_log_in(Lang::En, "Test : impossible de mettre la musique en pause : boom"),
            "Test: couldn't pause the music: boom"
        );
        assert_eq!(
            localize_log_in(Lang::En, "Test : round lance, aucune musique en lecture"),
            "Test: round started, no music playing"
        );
        assert_eq!(
            localize_log_in(Lang::En, "Serveur GSI en ecoute sur http://127.0.0.1:32123/"),
            "GSI server listening on http://127.0.0.1:32123/"
        );
        assert_eq!(
            localize_log_in(Lang::En, "Reprise forcee : rien en pause"),
            "Forced resume: nothing was paused"
        );
        assert_eq!(
            localize_log_in(
                Lang::En,
                "Demarre. Valorant: actif, CS2: inactif, automatisation: activee"
            ),
            "Started. Valorant: enabled, CS2: disabled, automation: enabled"
        );
        // Allemand / chinois / russe.
        assert_eq!(
            localize_log_in(Lang::De, "CS2 : partie quittee -> musique relancee (Spotify - Song)"),
            "CS2: Spiel verlassen -> Musik läuft wieder (Spotify - Song)"
        );
        assert_eq!(
            localize_log_in(Lang::Zh, "Automatisation activee"),
            "自动控制已开启"
        );
        assert_eq!(
            localize_log_in(Lang::Ru, "Adaptateur HUD initialise."),
            "HUD-адаптер инициализирован."
        );
        // Ligne inconnue : renvoyee telle quelle, sans panique.
        assert_eq!(localize_log_in(Lang::En, "HUD: raw=Idle action=None"), "HUD: raw=Idle action=None");
        // Sources traduites.
        assert_eq!(localize_source_in(Lang::En, "Moteur"), "Engine");
        assert_eq!(localize_source_in(Lang::Fr, "Moteur"), "Moteur");
        assert_eq!(localize_source_in(Lang::Zh, "Config"), "配置");
        assert_eq!(localize_source_in(Lang::En, "Valorant"), "Valorant");
    }

    #[test]
    fn settings_json_without_language_still_loads() {
        let legacy = r#"{"master_enabled":true,"valorant_enabled":true,"cs2_enabled":false}"#;
        let settings: crate::state::Settings = serde_json::from_str(legacy).expect("legacy settings");
        assert_eq!(settings.language, Lang::En);
        assert!(!settings.cs2_enabled);
    }
}
