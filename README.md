# Easy — LAN messenger 0.3.0 alpha

Rust-приложение Windows и Android ARM64, без центрального сервера, аккаунтов или телеметрии.

- Автообнаружение IPv4 UDP broadcast и TCP обмен (порт 45871).
- История текста и файлов, имя устройства, тема и режим скорости сохраняются локально.
- Список чатов с поиском, аватарами-инициалами, статусом сети, последним сообщением, лимонным акцентом.
- Карточки отправленных и полученных файлов, предпросмотр PNG/JPEG по кнопке. Windows: показ папки, выбор нескольких файлов и drag-and-drop. Файлы из одного выбора отправляются последовательно.
- Потоковая передача блоками 256 КиБ, подтверждение приёма, режим ∞ без искусственного ограничения (по умолчанию) или ограничение 1–10000 Мбит/с на отдельную передачу.
- Android: безопасная область экрана, оптимизированный подписанный APK, системный выбор нескольких документов через SAF, экспорт через «Сохранить как…». Выбранные документы копируются в частное хранилище для отправки и истории (до 64 ГиБ на файл, требует свободного места); прямой поток из URI пока не реализован. Java-адаптер вызывает только системные API; сеть и UI на Rust.
- Аватар пока локальный цвет и инициалы; удалённые аватары назначаются по ID. Встроенное видео/аудио, постоянная очередь офлайн, фоновый сервис и шифрование ещё не реализованы.
- Протокол v1 не аутентифицирован и не шифруется. Только доверенная сеть, не открывать порт в интернет. Проверка подписи APK не является проверкой сетевой безопасности.

Windows: cargo test --lib; cargo build --release --bin easy.
Android: SDK/NDK, rustup target add aarch64-linux-android; cargo install cargo-apk --version 0.10.0 --locked; cargo apk build --release --lib (нужен тестовый ключ).
CI публикует только Easy.apk и easy.exe в артефактах. Для постоянной подписи владелец добавляет Actions secrets EASY_KEYSTORE_B64 (base64 одно-ключевого keystore) и EASY_KEYSTORE_PASSWORD (пароль keystore и ключа). Без них используется временная тестовая подпись; смена ключа потребует удалить прежнее приложение (с потерей локальных данных). Никогда не публикуйте приватный ключ. CI компилирует Java-адаптер в DEX, добавляет в APK, выравнивает и заново подписывает. Обычный cargo apk build сам по себе не создаёт пригодную для запуска сборку с адаптером. 

## 0.3.0
- Очередь текстовых сообщений сохраняется в истории, повторяет отправку при обнаружении получателя, уникальный ID и ACK после сохранения. Для этой функции обновите оба устройства до 0.3.0; старые версии не понимают новый тип сообщения. Оба приложения должны работать; полноценный Android foreground service ещё не реализован.
- Автоматическое принятие файлов (выключено по умолчанию): любой участник сети может прислать файл. Проверяются имя и размер; сохраняется в частной папке, не открывается автоматически.
- Windows: трей, закрытие окна в трей, открытие/выход через меню и опциональный автозапуск через HKCU Run. Сигнал внимания окна для входящих сообщений, пока не полноценные системные уведомления.
- Шифрование и доверенные устройства исключены из дорожной карты по решению владельца. Использовать только в собственной защищённой сети.

## 0.4.0 alpha — фон и начало Turbo/Комфорт
- Входящие сообщения и принятые файлы записываются сетевым потоком в отдельный inbox до подтверждения. UI переносит их в историю после открытия, с дедупликацией по ID. При включённом Android-фоне foreground service показывает уведомление и наблюдает inbox. Сервис прекращается при уничтожении Activity/удалении задачи; нет гарантии работы при Doze, убийстве процесса, принудительном закрытии. Wake lock ограничен одним часом. Не реализованы независимое сетевое ядро сервиса, Android автозапуск, фоновая отправка очереди при остановленном UI, ручной приём файла из уведомления. Для получения файлов в фоне нужен автоприём.
- Буфер 1 МиБ в режиме ∞, адаптивный буфер при ограничении и измерение скорости за последний интервал. Скорость не измерена на реальной сети. Zero-copy, прямой SAF поток, докачка и тест скорости ещё предстоят.
- Поиск по содержимому открытого чата, фильтр файлов, сохранение всех предыдущих возможностей.

## 0.5.0 alpha — Комфорт
- Общая галерея вложений: категории фото/видео/аудио/другие, поиск по имени файла или устройства, страницы по 12 элементов, ограниченный кэш миниатюр. PNG/JPEG — предпросмотр.
- Android: встроенные системные VideoView/MediaPlayer с контролами, запись голосовых через MediaRecorder (AAC/M4A, до 5 минут, разрешение микрофона по запросу). Windows: запись WAV и аудиоплеер через WinMM MCI, видео открывается в системном плеере. Поддержка кодеков зависит от ОС. Голосовые пересылаются как обычные файлы, только онлайн. Запись не выполняется скрытно.
- Групповые чаты, Android-виджеты и полностью встроенный Windows-видеоплеер ещё не реализованы.

## 0.6.0 alpha
- Группы из 3–16 устройств, постоянная локальная история и индивидуальная очередь доставки текста каждому участнику. Группа появляется у остальных после первого сообщения. Состав фиксируется при создании; без редактирования состава, синхронизации прежней истории, групповых файлов и ретрансляции через других участников. Обновить все устройства. Без проверки личности, только своя LAN.
- В личном чате тест исходящей TCP-скорости по 16 МиБ данных без записи на диск; оба устройства должны быть 0.6.0. Это приблизительный замер, не гарантия скорости файлов.
- Буфер не превышает размер файла; экономия памяти для мелких передач. Виджеты, шифрование и доверенные устройства исключены. Прямой SAF/zero-copy/докачка и окончательные замеры Turbo ещё не завершены.

## 0.7.0 alpha — групповые файлы и докачка
- Файлы в личных и групповых чатах сохраняются в очереди; по каждому участнику отдельная доставка, до четырёх параллельных передач, одна на получателя. В группе есть карточки вложений, экспорт, просмотр и прогресс; файлы доступны в общей галерее.
- Новый ResumeFile протокол: стабильный ID, метаданные и SHA-256, подтверждение приёма только при первой попытке, сохранение .part и фактическая позиция докачки; SHA-256 перед подтверждением завершения. Сетевой сбой вызывает повтор при доступности получателя. Явный отказ/изменение файла останавливают попытки до ручного повтора. Исходный файл должен оставаться доступным и неизменным. При изменении содержимого может понадобиться отправить файл заново. Получатель хранит частичные файлы и метаданные до завершения; автоматическая очистка и отмена ещё не реализованы. Хеширование читает файл перед отправкой и после получения (дополнительный дисковый I/O). Обновить все устройства; старый входящий File протокол сохранён, но новые исходящие передачи требуют 0.7.0.
- Тест TCP с искусственным разрывом и проверкой докачки с 1 МиБ, тест SHA-256. Физические устройства и скорость не проверены.

## 0.8.0 alpha — Zero-copy (исходящие передачи)
- Режим ∞: Android/Linux sendfile64, Windows TransmitFile, блоки до 4 МиБ, без пользовательского буфера на этапе отправки. Докачка использует точный 64-битный offset; протокол ResumeFile не изменён. При Linux неподдерживаемой операции безопасный переход к буферу с известной позиции. Windows при неподдерживаемом API прекращает текущую сессию и повторяет через обычный буфер; нельзя повторять неизвестное количество отправленных байт на старом соединении. При лимите используется прежний регулируемый буфер.
- SHA-256 и приём на диск остаются буферизованными. Android SAF пока копирует выбранный файл перед отправкой. Zero-copy не означает полного отсутствия копий на всех уровнях ОС/драйвера; прирост скорости и нагрузки ещё требуется измерить.
- Добавлены loopback-тесты native API на диапазоне файла >4 МиБ с ненулевой позицией, и ограниченного режима. Сохраняются предыдущие тесты докачки и SHA-256. Никаких внешних серверов, шифрования или виджетов.

## 0.8.1 — исправление запуска Android
- hasCode=true для Java Activity/Service, extractNativeLibs=true. Проверка манифеста и x86_64 smoke test на эмуляторе API 34. ARM64 артефакт загружается отдельно. Logcat сохраняется для диагностики.
- Логирование Rust panic и ошибки eframe, отложенный запуск фонового сервиса до UI. Android sendfile64 разрешается лениво; если API недоступен, используется буфер. Windows Zero-copy не изменён.
- Точная причина сбоя на конкретном телефоне требует logcat. Не удаляйте данные без резервной копии.

## 0.8.2 — исправления интерфейса
- Android: системный EditText с полноценным IME для сообщений, поиска и имён (отдельное диалоговое поле, затем отправка из чата). Векторные кнопки микрофона, отправки, назад и настроек; текст вместо проблемных символов. Контраст тёмной темы улучшен.
- Фото отображаются прямо в личных и групповых сообщениях. Android: кадр видео через MediaMetadataRetriever и кнопка воспроизведения на карточке. Windows: видео-карточка с кнопкой воспроизведения, пока без кадра. Видео открывается в плеере по нажатию; без автовоспроизведения. Кэш 24 миниатюры, до двух задач, только видимые карточки.
- Для новых установок автоприём файлов, Windows автозапуск и Android фоновая работа включены по умолчанию. Существующие настройки сохраняются; Android автоматический запуск после перезагрузки не реализован (ограничения ОС). Автоприём относится ко всем устройствам LAN.

## 0.9.0 — обновлённый дизайн
- Android и Windows: логотип из предоставленного изображения, тёмный графит/салатово-жёлтый акцент, векторные кнопки, схематичные аватары по названию устройства, поиск по кнопке, компактный список, две колонки на ПК, меню чата, закреплённый снизу композер, фото/видео в сообщениях. Группы скрыты из навигации, код и история сохранены. Время в сообщениях пока UTC. Тип устройства определяется по имени, а не аппаратным метаданным.
- Android: настоящий EditText поверх поля композера, системная IME, без отдельного окна для личных сообщений. Остальные поля используют прежний системный диалог. Геометрия учитывает доступную область клавиатуры; требуется проверка на реальных устройствах. Windows: обычное поле egui. Видео Windows пока без кадра. Сетевой протокол не изменён.

## 0.9.1 — исправления Android
- Unicast-ответ на beacon, периодические адресные объявления и обновление адреса/статуса от входящих TCP. Совместимость старых beacon сохранена. Проверять оба устройства с новой версией; изоляция клиентов точки доступа может ограничивать LAN.
- Фокусируемый PopupWindow с собственным input channel и системной клавиатурой, вызываемый касанием композера, без центрального диалога. Требует проверки на физическом устройстве.
- Убраны подписи и кнопки под фото/видео, пропорциональные миниатюры, компактные индикаторы. Экспорт медиа в общей галерее. Insets относительно native surface, а не всего дисплея.

## 0.9.2 — Android composer and attachments
- Insets use Android system bars, actual native surface location and dimensions, with conservative startup fallback. Removed previous equality condition that could zero both insets.
- While native editor is open the Rust composer is hidden, preserving layout. Native composer has an attachment button; tapping it closes the input and opens the same SAF picker through Rust. Image insertion supports Android IME commitContent (API 25+) and clipboard image URI paste. Images are staged privately, sent only on explicit send; max 8 images, 64 MiB each. Provider MIME/URI support varies; no external clipboard access in background.
- Real-device keyboard, picker and image paste require verification. Networking unchanged.

CI: emulator smoke test now injects a synthetic LAN text peer, opens its chat, checks native keyboard focus, types ASCII and opens the SAF picker via the native composer plus button. Captures screenshots. Rich image paste still needs a physical keyboard/provider test.

## 0.9.3 — touch targets, compact bubbles and attachment actions
- Android reserves a minimum safe area even when OEM insets report zero. Lemon yellow/neutral charcoal theme. Chat bubble width determined by measured text or thumbnail aspect ratio instead of full-width RTL child. Media tap opens an external image viewer using a read-only URI-granted private attachment provider; other files tap-to-export on Android, tap-to-open on desktop. Audio/video retain playback controls. Staged screenshots can be submitted without reopening the editor. CI tests attachment picker before keyboard focus and again inside native composer. Real-device verification pending; the conservative inset floor may add extra padding on already-inset surfaces. No network changes.

## 0.9.4 — единый Android-композер и GIF
- Android: единственная нативная панель с кнопками вложения, записи и отправки, видимая сразу в личном чате. Rust только резервирует место. Клавиатура открывается при касании поля; после отправки редактор остаётся. Поведение OEM требует проверки.
- GIF определяются как фото, показываются в чате и галерее; анимация с ограничением до 90 кадров, 30 секунд и 3 МиБ уменьшенных кадров на GIF, иначе первый кадр. Декодирование асинхронно, перерисовка только видимых анимаций, исходники не меняются. Тест GIF добавлен.
- Светлее графитовый фон, фото и видео без цветного пузыря, компактный текст 17 pt, время в той же строке для коротких сообщений. Системные отступы сохранены, протокол не менялся.

## Android 0.11
The Android front end is now a standard Java Activity with native ListView, selectable TextView and EditText, using the existing Rust networking, persistence and transfer engine via a small JNI command/state bridge. Windows retains its Rust/egui UI. Animated media uses Android ImageDecoder on API 28+; older versions use still previews. The native gallery loads recent attachments in batches of 100, with search, filters and a load-more action. Group UI remains hidden as in previous versions.

## 0.12: chat and file manager
Android and desktop now have a separate file-manager view with per-peer folders, list/grid layout and sending files. Android previews selected attachments before sending; desktop accepts file picker and drag-and-drop. The file manager uses the same durable history and transfer queue as chat.

## 0.12.1
Tap messages or file cards to select multiple items. The action toolbar replaces per-item menus; copy text or filenames, open/save a single file, or confirm local deletion. Tap blank space to clear selection. Long-press message text on Android for standard Android text selection. Device icons can be changed by tapping the avatar; overrides are stored locally by peer ID, not display name.

## 1.0.0 — Дружок
The public-facing name and icon changed. Internal package, protocol and storage identifiers remain Easy for compatibility. See RELEASE_NOTES.md. Stable release publishing requires passing Android and Windows jobs and the configured persistent Android signing key.
