# Canopa Shell: bar, panels and launcher.
# Arabic translation: machine-assisted, needs review.

## Panel titles

shell-panel-calendar = التقويم
shell-panel-overview = نظرة عامة
shell-panel-quick-settings = الإعدادات السريعة
shell-panel-sound = الصوت
shell-panel-network = الشبكة
shell-panel-notifications = الإشعارات
shell-panel-idle-inhibitor = منع الخمول
shell-panel-battery = البطارية
shell-panel-workspaces = مساحات العمل
shell-panel-focused-window = النافذة النشطة
shell-panel-launcher = المشغّل
shell-panel-choose-item = اختر عنصرًا
shell-panel-wifi = Wi-Fi

## Built-in bar buttons (config/default.kdl `label-id` and `tooltip-id`)

shell-module-search = بحث
shell-module-overview = نظرة عامة
shell-module-controls = عناصر التحكم
shell-module-bluetooth = Bluetooth
shell-module-power-and-display = الطاقة والشاشة
shell-provider-bluetooth-description = الأجهزة والإقران
shell-bluetooth-on = لا أجهزة
shell-bluetooth-connected-count = { $count ->
    [zero] لا أجهزة متصلة
    [one] جهاز واحد متصل
    [two] جهازان متصلان
    [few] { $count } أجهزة متصلة
    [many] { $count } جهازًا متصلًا
   *[other] { $count } جهاز متصل
}
shell-provider-power-description = البطارية ووضع الطاقة والسطوع
shell-provider-wifi-description = شبكات Wi-Fi والاتصالات
shell-tile-details = إعدادات { $name }
shell-battery-title = البطارية
shell-battery-charging = قيد الشحن
shell-battery-full = مشحونة بالكامل
shell-battery-plugged-in = موصولة بالكهرباء ولا تُشحن
shell-battery-on-battery = على طاقة البطارية
shell-battery-summary = البطارية { $percent } · { $state }
shell-battery-time-left = متبقٍ { $time }
shell-battery-time-until-full = { $time } حتى اكتمال الشحن
shell-battery-low = البطارية منخفضة
shell-battery-low-body = { $charge }. صِل الشاحن قريبًا.
shell-battery-critical = البطارية على وشك النفاد
shell-battery-critical-body = { $charge }. صِل الشاحن الآن.
shell-battery-charge-time = { $percent } · { $time }
shell-module-lock = قفل
shell-module-suspend = تعليق
shell-module-hibernate = إسبات
shell-module-log-out = تسجيل الخروج
shell-module-reboot = إعادة التشغيل
shell-module-power-off = إيقاف التشغيل
shell-module-power = الطاقة
shell-tooltip-launcher = المشغّل
shell-tooltip-overview = نظرة عامة
shell-tooltip-quick-settings = الإعدادات السريعة
shell-tooltip-workspace = مساحة العمل { $index }

## Built-in menus (config/default.kdl `title-id`, `prompt-id`, `label-id`)

shell-menu-launcher-prompt = ابحث عن التطبيقات والملفات، أو احسب 12 × 3
shell-menu-log-out-title = تسجيل الخروج؟
shell-menu-reboot-title = إعادة التشغيل؟
shell-menu-power-off-title = إيقاف التشغيل؟
shell-menu-power-title = الطاقة
shell-menu-log-out-more = تسجيل الخروج…
shell-menu-reboot-more = إعادة التشغيل…
shell-menu-power-off-more = إيقاف التشغيل…
shell-menu-unsaved-work = قد تفقد العمل غير المحفوظ.
shell-menu-cancel = إلغاء
shell-menu-log-out = تسجيل الخروج
shell-menu-reboot = إعادة التشغيل
shell-menu-power-off = إيقاف التشغيل

## Calendar

shell-calendar-today = اليوم
shell-calendar-today-cell = اليوم، { $date }
shell-calendar-previous-month = الشهر السابق
shell-calendar-next-month = الشهر التالي
shell-calendar-week = الأسبوع { $number }
shell-calendar-upcoming = القادمة
shell-calendar-no-events = لا مواعيد هذا الأسبوع
shell-calendar-no-events-day = لا مواعيد
shell-calendar-now = الآن
shell-calendar-in-minutes = خلال { $minutes } د
shell-calendar-fewer-events = إظهار أقل
shell-calendar-more-events = { $count ->
    [zero] لا أحداث قادمة أخرى
    [one] حدث قادم آخر
    [two] حدثان قادمان آخران
    [few] { $count } أحداث قادمة أخرى
    [many] { $count } حدثًا قادمًا آخر
   *[other] { $count } حدث قادم آخر
}
shell-calendar-all-day = طوال اليوم
shell-calendar-tomorrow = غدًا
shell-calendar-ends-next-day = { $time } في اليوم التالي

## Shared control words

shell-switch-on = مفعّل
shell-switch-off = متوقف
shell-status-unavailable = غير متاح
shell-action-retry = إعادة المحاولة
shell-control-description-status = { $description }، { $status }

## Notifications module

shell-notifications-do-not-disturb = عدم الإزعاج
shell-dnd-until = حتى { $time }
shell-dnd-until-inline = حتى { $time }
shell-dnd-scheduled-until = مجدول حتى { $time }
shell-dnd-scheduled-until-inline = مجدول حتى { $time }
shell-dnd-until-turned-off = حتى إيقافه يدويًا
shell-dnd-until-turned-off-inline = حتى إيقافه يدويًا
shell-dnd-weekday-time = { $weekday } { $time }
shell-notifications-fullscreen = ملء الشاشة: تُحفظ اللافتات بصمت
shell-notifications-screen-sharing = مشاركة الشاشة: اللافتات مخفية
shell-notifications-attention = { $count ->
        [zero] لا إشعارات تتطلب انتباهك
        [one] إشعار واحد يتطلب انتباهك
        [two] إشعاران يتطلبان انتباهك
        [few] { $count } إشعارات تتطلب انتباهك
        [many] { $count } إشعارًا يتطلب انتباهك
       *[other] { $count } إشعار يتطلب انتباهك
    }
shell-notifications-dnd-off = عدم الإزعاج متوقف
shell-notifications-dnd-on-detail = عدم الإزعاج مفعّل ({ $detail })
shell-notifications-click-help = انقر للفتح · انقر بالزر الأيمن لتبديل عدم الإزعاج
shell-notifications-unavailable-reconnecting = الإشعارات غير متاحة · جارٍ إعادة الاتصال
shell-notifications-count-dnd = { $count } · عدم الإزعاج
shell-notifications-unavailable = الإشعارات غير متاحة
shell-notifications-banners-paused = اللافتات موقوفة مؤقتًا · { $detail }
shell-notifications-banners-allowed = اللافتات مسموح بها
shell-privacy-title = قيد الاستخدام الآن
shell-privacy-screen = الشاشة
shell-privacy-camera = الكاميرا
shell-privacy-microphone = الميكروفون
shell-privacy-used-by = { $kind }: { $applications }
shell-privacy-unknown-application = تطبيق غير معروف
shell-privacy-window = نافذة واحدة
shell-privacy-just-started = بدأ للتو
shell-privacy-nothing = لا يوجد تسجيل
shell-privacy-stop = إيقاف
shell-privacy-sound = الصوت…
shell-privacy-action-failed = لم ينجح ذلك. حاول مرة أخرى.

## Idle inhibitor module

shell-idle-help-off = منع الخمول متوقف · انقر لإبقاء الشاشة مضاءة
shell-idle-help-on = منع الخمول مفعّل · انقر للسماح بالخمول
shell-idle-help-pending = جارٍ تحديث منع الخمول…
shell-idle-help-unavailable = منع الخمول غير متاح · يتطلب دعم مدير النوافذ
shell-idle-inhibited = الخمول ممنوع
shell-idle-keep-awake = إبقاء الشاشة مضاءة
shell-night-light = الإضاءة الليلية
shell-night-light-until = حتى { $time }
shell-idle-paused = خمول الشاشة موقوف مؤقتًا
shell-idle-automatic = يمكن أن تدخل الشاشة في الخمول تلقائيًا
shell-idle-updating = جارٍ التحديث…
shell-idle-stasis-unavailable = Stasis غير متاح
shell-idle-compositor-unavailable = غير متاح مع مدير النوافذ هذا
shell-idle-wait = انتظر
shell-idle-stasis-help = Stasis: { $state } · ملف التعريف: { $profile } · الإبقاء اليدوي: { $hold ->
        [on] مفعّل
       *[off] متوقف
    } · انقر لتبديل الإبقاء اليدوي
shell-idle-stasis-help-unavailable = Stasis غير متاح · ابدأ canopa-idle وثبّت الخدمة التي يعتمد عليها

## Network, sound and media cards

shell-network-wifi = Wi-Fi
shell-network-wired = سلكي
shell-network-vpn = VPN
shell-network-network = الشبكة
shell-network-online = متصل
shell-network-limited = اتصال محدود
shell-network-offline = غير متصل
shell-network-unknown = غير معروف
shell-network-connected = متصل
shell-network-portal = يلزم تسجيل الدخول
shell-network-with-vpn = { $description } · VPN: { $vpn }
shell-network-status-unavailable = حالة الشبكة غير متاحة
shell-network-ethernet = Ethernet
shell-network-vpn-named = VPN { $name }
shell-network-airplane = وضع الطيران
shell-network-connecting-to = جارٍ الاتصال بـ { $network }
shell-network-connecting = جارٍ الاتصال
shell-network-not-connected = غير متصل
shell-network-wifi-off = Wi-Fi متوقف
shell-network-signal-strong = إشارة قوية
shell-network-signal-good = إشارة جيدة
shell-network-signal-fair = إشارة متوسطة
shell-network-signal-weak = إشارة ضعيفة
shell-network-sign-in = يلزم تسجيل الدخول
shell-network-no-internet = لا إنترنت
shell-network-link-connected = متصل
shell-network-refused = تعذّر تبديل Wi-Fi: { $reason }
shell-network-airplane-refused = تعذّر تبديل وضع الطيران: { $reason }
shell-volume-sound = الصوت
shell-volume-muted = الإخراج مكتوم
shell-volume-devices = مكبرات الصوت والميكروفونات
shell-volume-unavailable = حالة الصوت غير متاحة
shell-volume-level = مستوى الإخراج
shell-volume-mute = كتم الإخراج
shell-volume-level-value = مستوى الإخراج، { $level }
shell-volume-decrease = خفض مستوى الصوت
shell-volume-increase = رفع مستوى الصوت
shell-media-title = الوسائط
shell-tooltip-volume = { $value }%

## Bar and panel chrome

shell-back = رجوع
shell-close = إغلاق
shell-search = بحث
shell-bar-name = شريط Canopa
shell-bar-name-on-output = شريط Canopa على { $output }
shell-tray-menu = قائمة علبة النظام
shell-workspace-label = مساحة العمل
shell-config-alert = خطأ في الإعدادات
shell-config-alert-description = رُفض ملف إعدادات Shell
shell-list-use-custom-value = استخدام قيمة مخصصة
shell-list-use-custom-value-named = استخدام القيمة المخصصة { $value }
shell-provider-failed = توقفت هذه اللوحة عن العمل
shell-provider-failed-explanation = توقف البرنامج الذي يوفرها أو تعذّر بدؤه. أعد المحاولة لبدئه من جديد.
shell-provider-failed-details = التفاصيل
shell-provider-retry = إعادة المحاولة
shell-provider-value-too-long = القيمة طويلة جدًا. اختصرها وحاول مرة أخرى.
shell-provider-input-changed = تغيّر هذا الحقل. راجع ما أدخلته وحاول مرة أخرى.
shell-provider-input-unavailable = لم يعد هذا الحقل متاحًا.
shell-provider-selected = المحدد: { $label }

## Bar accessibility (names read by screen readers)

shell-a11y-clock = الساعة
shell-a11y-battery = البطارية
shell-a11y-battery-full = مشحونة بالكامل
shell-a11y-battery-not-charging = لا تُشحن
shell-a11y-battery-charging = قيد الشحن
shell-a11y-battery-discharging = قيد التفريغ
shell-a11y-battery-critical = على وشك النفاد
shell-a11y-battery-low = منخفضة
shell-a11y-network = الشبكة
shell-a11y-keyboard-layout = تخطيط لوحة المفاتيح
shell-show-password = إظهار كلمة المرور
shell-hide-password = إخفاء كلمة المرور
shell-a11y-secured = محمية
shell-a11y-volume = مستوى الصوت
shell-a11y-volume-muted = مكتوم
shell-a11y-notifications = الإشعارات
shell-a11y-unavailable = غير متاح
shell-a11y-attention = { $count ->
        [0] لا شيء يتطلب انتباهك
        [zero] لا شيء يتطلب انتباهك
        [one] واحد يتطلب انتباهك
        [two] اثنان يتطلبان انتباهك
        [few] { $count } تتطلب انتباهك
        [many] { $count } تتطلب انتباهك
       *[other] { $count } تتطلب انتباهك
    }
shell-a11y-dnd-on = عدم الإزعاج مفعّل
shell-a11y-workspace = مساحة العمل { $label }
shell-a11y-workspace-focused = محل التركيز
shell-a11y-workspace-active = نشطة
shell-a11y-workspace-urgent = عاجلة
shell-a11y-tray-item = عنصر في علبة النظام
shell-a11y-tray = علبة النظام
shell-a11y-taskbar = شريط المهام
shell-a11y-taskbar-pinned = مثبّت
shell-a11y-taskbar-focused = محل التركيز
shell-a11y-minimap = شريط النوافذ
shell-a11y-minimap-column = العمود { $column } من { $columns }
shell-a11y-minimap-empty = لا نوافذ
shell-a11y-layout-announcer = تخطيط النوافذ
shell-a11y-layout-column = العمود { $column } من { $columns }
shell-a11y-layout-tile = النافذة { $tile } من { $tiles }
shell-a11y-layout-tab = اللسان { $tab } من { $tabs }
shell-a11y-layout-workspace = مساحة العمل { $workspace }
shell-a11y-minimap-floating = { $count ->
    [zero] لا نوافذ عائمة
    [one] نافذة عائمة واحدة
    [two] نافذتان عائمتان
    [few] { $count } نوافذ عائمة
    [many] { $count } نافذة عائمة
   *[other] { $count } نافذة عائمة
}
shell-taskbar-windows = { $count ->
    [zero] لا نوافذ
    [one] نافذة واحدة
    [two] نافذتان
    [few] { $count } نوافذ
    [many] { $count } نافذة
   *[other] { $count } نافذة
}
shell-taskbar-open = فتح
shell-taskbar-new-window = نافذة جديدة
shell-taskbar-starting = جارٍ بدء { $name }…
shell-taskbar-pin = تثبيت في شريط المهام
shell-taskbar-unpin = إلغاء التثبيت من شريط المهام
shell-taskbar-quit = إنهاء
shell-workspace-numbered = مساحة العمل { $number }
shell-workspace-rename = إعادة التسمية…
shell-workspace-move-up = نقل لأعلى
shell-workspace-move-down = نقل لأسفل
shell-workspace-rename-prompt = إعادة تسمية «{ $name }»
shell-workspace-rename-default = استخدام الاسم المرقّم
shell-taskbar-quit-windows = { $count ->
    [zero] إنهاء
    [one] إنهاء · إغلاق نافذة واحدة
    [two] إنهاء · إغلاق نافذتين
    [few] إنهاء · إغلاق { $count } نوافذ
    [many] إنهاء · إغلاق { $count } نافذة
   *[other] إنهاء · إغلاق { $count } نافذة
}
shell-taskbar-scratchpad = مخبأ النوافذ
shell-hover-card-more-windows = { $count ->
    [zero] لا نوافذ أخرى
    [one] نافذة أخرى
    [two] نافذتان أخريان
    [few] { $count } نوافذ أخرى
    [many] { $count } نافذة أخرى
   *[other] { $count } نافذة أخرى
}
shell-workspace-empty = فارغة
shell-a11y-minimap-pinned-left = مثبّتة على الحافة اليسرى
shell-a11y-minimap-pinned-right = مثبّتة على الحافة اليمنى
shell-a11y-image = صورة

## Notices

shell-notice-open-file = فتح الملف
shell-notice-open-settings = فتح الإعدادات
shell-notice-try-again = إعادة المحاولة
shell-config-notice-summary = خطأ في إعدادات Shell
shell-config-notice-defaults = بدأ Canopa Shell بتخطيطه المضمّن. أصلح الملف واحفظه لتطبيق إعداداتك.
shell-config-notice-previous = أبقى Canopa Shell على آخر إعدادات صالحة. أصلح الملف واحفظه لتطبيق تغييراتك.

## Session actions (suspend, hibernate, reboot, power off)

shell-session-failed = { $action ->
        [suspend] تعذّر التعليق
        [hibernate] تعذّر الإسبات
        [reboot] تعذّرت إعادة التشغيل
       *[power-off] تعذّر إيقاف التشغيل
    }
shell-session-not-authorized = { $action ->
        [suspend] لا يُسمح لك بالتعليق الآن، أو أُلغيت المصادقة.
        [hibernate] لا يُسمح لك بالإسبات الآن، أو أُلغيت المصادقة.
        [reboot] لا يُسمح لك بإعادة التشغيل الآن، أو أُلغيت المصادقة.
       *[power-off] لا يُسمح لك بإيقاف التشغيل الآن، أو أُلغيت المصادقة.
    }
shell-session-logind-unavailable = مدير تسجيل الدخول (systemd-logind) غير متاح على ناقل النظام.
shell-session-blocked = { $count ->
        [one] يمنع ذلك { $blockers }. أنهِ العمل في هذا التطبيق أو أغلقه، ثم حاول مرة أخرى.
        [two] يمنع ذلك { $blockers }. أنهِ العمل في هذين التطبيقين أو أغلقهما، ثم حاول مرة أخرى.
       *[other] يمنع ذلك { $blockers }. أنهِ العمل في هذه التطبيقات أو أغلقها، ثم حاول مرة أخرى.
    }
shell-session-blocked-by = يمنع ذلك { $blockers }.
shell-session-timed-out = لم يستجب مدير تسجيل الدخول في الوقت المحدد.
shell-session-more-blockers = { $count ->
        [zero] لا تطبيقات أخرى
        [one] تطبيق آخر
        [two] تطبيقان آخران
        [few] { $count } تطبيقات أخرى
        [many] { $count } تطبيقًا آخر
       *[other] { $count } تطبيق آخر
    }

## On-screen display

shell-osd-name = العرض على الشاشة
shell-osd-volume = مستوى الصوت
shell-osd-microphone = الميكروفون
shell-osd-brightness = السطوع
shell-osd-keyboard-brightness = سطوع لوحة المفاتيح
shell-osd-muted = مكتوم
shell-osd-off = متوقف
shell-osd-unavailable = غير متاح
shell-osd-announce-muted = مكتوم
shell-osd-announce-off = متوقف
shell-osd-announce-unavailable = غير متاح
shell-osd-announcement = { $channel } { $value }
shell-osd-announcement-device = { $channel } { $value }، { $device }

## Sound provider

shell-audio-title = الصوت
shell-audio-unavailable = الصوت غير متاح. جارٍ إعادة الاتصال…
shell-audio-outputs = مكبرات الصوت وسماعات الرأس
shell-audio-no-outputs = لا أجهزة إخراج متاحة.
shell-audio-inputs = الميكروفونات
shell-audio-no-inputs = لا أجهزة إدخال متاحة.
shell-audio-output-volume = مستوى صوت الإخراج
shell-audio-set-output = استخدام للإخراج
shell-audio-default-output = الإخراج الافتراضي
shell-audio-input-level = مستوى الإدخال
shell-audio-set-input = استخدام للإدخال
shell-audio-default-input = الإدخال الافتراضي
shell-audio-mute = كتم
shell-audio-unmute = إلغاء الكتم
shell-audio-muted = مكتوم
shell-audio-applying = جارٍ تطبيق التغيير…
shell-audio-muted-applying = مكتوم · جارٍ تطبيق التغيير…
shell-audio-too-many-changes = تغييرات صوت كثيرة قيد الانتظار. حاول مرة أخرى.
shell-media-position = الموضع

## Media provider

shell-media-automatic = تلقائي
shell-media-player = مشغّل الوسائط
shell-media-player-option = { $player } · { $status }
shell-media-playing = قيد التشغيل
shell-media-paused = متوقف مؤقتًا
shell-media-stopped = متوقف
shell-media-play = تشغيل
shell-media-pause = إيقاف مؤقت
shell-media-previous = السابق
shell-media-next = التالي
shell-media-no-players = لا مشغّلات وسائط مفتوحة.
shell-media-unavailable = الوسائط غير متاحة. جارٍ إعادة الاتصال…
shell-media-timed-out-retry = انتهت مهلة التحكم في الوسائط. حاول مرة أخرى.
shell-media-busy = عناصر التحكم في الوسائط مشغولة
shell-media-timed-out = انتهت مهلة التحكم في الوسائط
shell-media-disconnected = انقطع الاتصال بعناصر التحكم في الوسائط
shell-media-player-gone = لم يعد مشغّل الوسائط متاحًا
shell-media-expired = انتهت صلاحية طلب الوسائط؛ حاول مرة أخرى

## Wi-Fi provider

shell-wifi-title = Wi-Fi
shell-wifi-unavailable = Wi-Fi غير متاح
shell-wifi-check-again = التحقق مجددًا
shell-wifi-set-up-in-settings = الإعداد من الإعدادات
shell-wifi-enterprise-in-settings = انضم إلى شبكات WPA-Enterprise من صفحة الشبكة في الإعدادات.
shell-wifi-credential-required = يلزم إدخال بيانات الاعتماد
shell-wifi-credential-rejected = رُفضت بيانات الاعتماد
shell-wifi-off = Wi-Fi متوقف
shell-wifi-airplane-off = إيقاف وضع الطيران
shell-wifi-turn-on = تشغيل Wi-Fi
shell-wifi-turn-off = إيقاف Wi-Fi
shell-wifi-connecting = جارٍ الاتصال بـ { $network }
shell-wifi-connected = متصل بـ { $network }
shell-wifi-scanning-networks = جارٍ البحث عن شبكات Wi-Fi
shell-wifi-choose = اختر شبكة Wi-Fi
shell-wifi-disconnect = قطع الاتصال
shell-wifi-forget = نسيان { $network }
shell-wifi-problem = مشكلة في Wi-Fi
shell-wifi-credential-title = بيانات اعتماد الشبكة
shell-wifi-credential-prompt = أدخل بيانات اعتماد { $network }
shell-wifi-credential-label = بيانات اعتماد الشبكة
shell-wifi-connect = اتصال
shell-wifi-scanning = جارٍ البحث
shell-wifi-refresh = تحديث
shell-wifi-error-target-changed = تغيّرت الشبكة المحددة. اخترها من جديد.
shell-wifi-error-no-control = تأكد من أن NetworkManager أو iwd يعمل، ثم حاول مرة أخرى.
shell-wifi-error-no-backend = لا تتوفر خدمة مدعومة للتحكم في Wi-Fi.
shell-wifi-error-scan-failed = فشل البحث عن شبكات Wi-Fi.
shell-wifi-error-connection-failed = فشل الاتصال.
shell-wifi-error-credential-rejected = رُفضت بيانات اعتماد الشبكة.
shell-wifi-error-unsupported = شبكة Wi-Fi هذه غير مدعومة.
shell-wifi-error-authorization-required = يلزم إذن للتحكم في Wi-Fi.
shell-wifi-cancel = إلغاء
shell-wifi-join = انضمام
shell-wifi-join-other-action = الانضمام إلى شبكة أخرى…
shell-wifi-forget-action = نسيان
shell-wifi-saved = محفوظة
shell-wifi-security-open = مفتوحة
shell-wifi-security-secured = محمية
shell-wifi-security-enterprise = للمؤسسات
shell-wifi-signal = الإشارة { $signal }
shell-wifi-status-connected = متصل
shell-wifi-status-connecting = جارٍ الاتصال…
shell-wifi-status-failed = تعذّر الاتصال
shell-wifi-password-length = تتكون كلمة مرور Wi-Fi من 8 إلى 63 محرفًا.
shell-wifi-password-too-short = استخدم 8 محارف على الأقل
shell-wifi-check-password = تعذّر الاتصال. تحقق من كلمة المرور وحاول مرة أخرى.
shell-wifi-out-of-range = لم تعد هذه الشبكة في النطاق.
shell-wifi-needs-provisioning = تحتاج { $network } إلى ملف إعداد في /var/lib/iwd.
shell-wifi-wrong-password = كلمة المرور خاطئة. تحقق منها وحاول مرة أخرى.
shell-wifi-password-needed = لم تعد كلمة المرور المحفوظة صالحة. أدخلها من جديد.
shell-wifi-password-for = كلمة مرور { $network }
shell-wifi-sign-in = يلزم تسجيل الدخول
shell-wifi-no-internet = لا إنترنت
shell-wifi-more = الإجراءات
shell-wifi-open-sign-in = فتح صفحة تسجيل الدخول
shell-wifi-details = التفاصيل
shell-wifi-looking = جارٍ البحث عن شبكات
shell-wifi-none-found = لم يُعثر على شبكات
shell-wifi-scan-failed = تعذّر تحديث القائمة
shell-wifi-try-again = إعادة المحاولة
shell-wifi-network-settings = إعدادات الشبكة

## Bluetooth panel

shell-bluetooth-title = Bluetooth
shell-bluetooth-visible-as = مفعّل · مرئي باسم «{ $name }»
shell-bluetooth-my-devices = أجهزتي
shell-bluetooth-other-devices = أجهزة أخرى
shell-bluetooth-not-connected = غير متصل
shell-bluetooth-battery = البطارية { $level }
shell-bluetooth-no-paired = لا أجهزة مقترنة
shell-bluetooth-no-paired-hint = اختر «البحث عن أجهزة» لإقران جهاز.
shell-bluetooth-no-adapters = لم يُعثر على محوّلات Bluetooth.
shell-bluetooth-unavailable = خدمة Bluetooth غير متاحة.
shell-bluetooth-searching = جارٍ البحث عن أجهزة…
shell-bluetooth-turn-on = تشغيل
shell-bluetooth-turn-off = إيقاف
shell-bluetooth-find-devices = البحث عن أجهزة
shell-bluetooth-stop-searching = إيقاف البحث
shell-bluetooth-connected = متصل
shell-bluetooth-paired = مقترن
shell-bluetooth-available = متاح
shell-bluetooth-connect = اتصال
shell-bluetooth-disconnect = قطع الاتصال
shell-bluetooth-forget = نسيان
shell-bluetooth-pair = إقران
shell-bluetooth-confirm-code = هل يعرض الجهاز الآخر الرمز { $code }؟
shell-bluetooth-authorize = هل تسمح بطلب الإقران هذا؟
shell-bluetooth-service = هل تسمح لهذا الجهاز بالاتصال؟
shell-bluetooth-enter-pin = أدخل رمز PIN الظاهر على الجهاز الآخر.
shell-bluetooth-enter-passkey = أدخل الرمز المكوّن من ستة أرقام الظاهر على الجهاز الآخر.
shell-bluetooth-type-pin = اكتب { $pin } على الجهاز الآخر واضغط Enter.
shell-bluetooth-type-passkey = اكتب { $passkey } على الجهاز الآخر واضغط Enter (أُدخل { $entered } من 6 أرقام).
shell-bluetooth-pair-with = الإقران مع { $device }
shell-bluetooth-pairing-code = رمز الإقران
shell-bluetooth-invalid-code = أدخل رمز إقران صالحًا.
shell-bluetooth-waiting = في انتظار الجهاز…
shell-bluetooth-cancel-pairing = إلغاء الإقران
shell-bluetooth-confirm = تأكيد
shell-bluetooth-pairing-canceled = أُلغي الإقران.
shell-bluetooth-change-failed = تعذّر على Bluetooth تطبيق التغيير.
shell-bluetooth-pairing-failed = فشل الإقران أو الاتصال عبر Bluetooth.

## Power and brightness panel

shell-power-title = الطاقة والسطوع
shell-power-built-in-display = الشاشة المدمجة
shell-power-brightness-unavailable = سطوع الشاشة غير متاح في هذه الجلسة.
shell-power-profile = وضع الطاقة
shell-power-profile-active = النشط: { $profile }
shell-power-saver = توفير الطاقة
shell-power-balanced = متوازن
shell-power-performance = الأداء
shell-power-profiles-unavailable = خدمة أوضاع الطاقة غير متاحة.
shell-power-change-failed = تعذّر على النظام تطبيق التغيير.

## Launcher: scope keywords
# Words that start a scoped search, besides the English ones. List alternatives
# separated by spaces, without diacritics or punctuation other than "-".

shell-keyword-apps = تطبيقات برامج
shell-keyword-files = ملفات
shell-keyword-recent = حديثة أخيرة اخيرة
shell-keyword-windows = نوافذ
shell-keyword-settings = إعدادات اعدادات
shell-keyword-clipboard = حافظة الحافظة
shell-keyword-snippets = مقتطفات
shell-keyword-emoji = إيموجي ايموجي
shell-keyword-symbol = رمز رموز

## Launcher: window, search field and results

shell-launcher-scope-all = الكل
shell-launcher-scope-apps = التطبيقات
shell-launcher-scope-files = الملفات
shell-launcher-scope-windows = النوافذ
shell-launcher-scope-settings = الإعدادات
shell-launcher-search-apps = البحث في التطبيقات
shell-launcher-search-files = البحث في الملفات
shell-launcher-search-windows = البحث في النوافذ
shell-launcher-search-settings = البحث في الإعدادات
shell-launcher-close = إغلاق المشغّل
shell-launcher-close-hint = إغلاق المشغّل · { $key }
shell-launcher-clear = مسح
shell-launcher-clear-search = مسح البحث
shell-launcher-clear-search-hint = مسح البحث · { $key }
shell-launcher-calculator = الآلة الحاسبة
shell-launcher-select = تحديد
shell-launcher-installed-apps = التطبيقات المثبّتة
shell-launcher-browse = تصفح
shell-launcher-results = النتائج
shell-launcher-home-folder = المجلد الرئيسي
shell-launcher-section-pinned = المثبّتة
shell-launcher-section-recent = الأخيرة
shell-launcher-section-all-apps = كل التطبيقات
shell-launcher-section-windows = النوافذ
shell-launcher-section-apps = التطبيقات
shell-launcher-section-files = الملفات
shell-launcher-section-settings = الإعدادات
shell-launcher-actions = الإجراءات
shell-launcher-actions-for = إجراءات { $name }
shell-launcher-open = فتح
shell-launcher-open-named = فتح { $name }
shell-launcher-launch = تشغيل { $name }
shell-launcher-no-matches = لا نتائج
shell-launcher-advice-scope = جرّب كلمة أخرى أو اختر «الكل».
shell-launcher-advice-spelling = تحقق من الإملاء أو جرّب بحثًا أقصر.
shell-launcher-match-count = { $count ->
        [zero] لا نتائج
        [one] نتيجة واحدة
        [two] نتيجتان
        [few] { $count } نتائج
        [many] { $count } نتيجة
       *[other] { $count } نتيجة
    }
shell-launcher-match-count-approximate = { $count ->
        [zero] لا نتائج
        [one] نتيجة واحدة
        [two] نتيجتان
        [few] { $count } نتائج
        [many] { $count } نتيجة
       *[other] { $count } نتيجة
    } · { $approximate } تقريبية
shell-launcher-hint-unpin = إزالة هذه النتيجة من اقتراحات المشغّل
shell-launcher-hint-pin = إبقاء هذه النتيجة في اقتراحات المشغّل
shell-launcher-hint-alias = العثور على هذه النتيجة بكلمة بحث مخصصة
shell-key-escape = Esc
shell-key-enter = Enter
shell-key-tab = Tab
shell-key-ctrl-digit = Ctrl+{ $digit }

## Launcher: sessions, apps and status

shell-launcher-application = تطبيق
shell-launcher-application-action = إجراء تطبيق
shell-launcher-matched-command = تطابق مع ملف التطبيق أو اسم الأمر
shell-launcher-matched-description = تطابق مع وصف التطبيق
shell-launcher-matched-keywords = تطابق مع الكلمات المفتاحية للتطبيق
shell-launcher-approximate-match = تطابق تقريبي مع كلمة مفتاحية
shell-launcher-open-with-path = فتح باستخدام · { $path }
shell-launcher-open-with-file = فتح باستخدام: { $file }
shell-launcher-filter-actions = تصفية الإجراءات
shell-launcher-filter-applications = تصفية التطبيقات
shell-launcher-snippet-name = اسم المقتطف
shell-launcher-alias-for = اسم مستعار لـ { $name }
shell-launcher-applying-action = جارٍ تنفيذ الإجراء…
shell-launcher-snippet-name-help = اكتب اسمًا للمقتطف واضغط Enter للحفظ
shell-launcher-alias-help = اكتب اسمًا مستعارًا فريدًا من كلمة واحدة ثم اضغط Enter · الحقل الفارغ يزيل الاسم المستعار
shell-launcher-query-too-long = لا يمكن أن يتجاوز البحث { $bytes } بايت
shell-launcher-enter-expression = أدخل عملية حسابية
shell-launcher-enter-file-name = أدخل اسم ملف أو مجلد
shell-launcher-enter-command = أدخل أمرًا
shell-launcher-run = تشغيل
shell-launcher-run-in-terminal = تشغيل في الطرفية
shell-launcher-run-command = تشغيل أمر
shell-launcher-finding-applications = جارٍ البحث عن التطبيقات…
shell-launcher-calculating = جارٍ الحساب…
shell-launcher-top-matches = تُعرض التطبيقات الأعلى ترتيبًا.
shell-launcher-indexing-files = جارٍ فهرسة أسماء الملفات…
shell-launcher-searching-files = جارٍ البحث في الملفات…
shell-launcher-searching-extension = جارٍ البحث في { $name }…
shell-launcher-application-gone = لم يعد التطبيق متاحًا
shell-launcher-could-not-start = تعذّر بدء { $name }: { $error }
shell-launch-failed = لم يبدأ { $name }
shell-launch-exited = أُغلق التطبيق قبل فتح أي نافذة.
shell-launcher-action-failed = تعذّر تنفيذ الإجراء؛ تأكد من توفر التطبيق أو الملف
shell-launcher-more-matches = توجد نتائج أخرى؛ حدّد بحثك أكثر
shell-launcher-query-long = نص البحث طويل جدًا
shell-launcher-extension-error = { $name }: { $error }
shell-launcher-preferences-stopped = توقفت عملية تفضيلات المشغّل
shell-launcher-remove-alias = إزالة الاسم المستعار
shell-launcher-save-alias = حفظ الاسم المستعار
shell-launcher-save-alias-named = حفظ الاسم المستعار: { $alias }
shell-launcher-pinned = مثبّت
shell-launcher-shortcut = اختصار
shell-launcher-pinned-alias = مثبّت · { $alias }
shell-launcher-shortcut-alias = اختصار · { $alias }
shell-launcher-switch-to = الانتقال إليه
shell-launcher-new-window = نافذة جديدة
shell-launcher-running-application = تطبيق قيد التشغيل
shell-launcher-unpin = إلغاء التثبيت من المشغّل
shell-launcher-pin = تثبيت في المشغّل
shell-launcher-set-alias = تعيين اسم مستعار للبحث…
shell-launcher-edit-alias = تعديل الاسم المستعار للبحث…
shell-session-confirmed-label = { $action }…
shell-session-row = الجلسة
shell-session-row-confirms = الجلسة · يُطلب التأكيد
shell-session-lock-keywords = قفل اقفل شاشة الشاشة جلسة تأمين
shell-session-log-out-keywords = تسجيل الخروج خروج إنهاء انهاء الجلسة
shell-session-suspend-keywords = تعليق سكون نوم استعداد
shell-session-hibernate-keywords = إسبات اسبات سبات سكون قرص
shell-session-reboot-keywords = إعادة اعادة التشغيل تشغيل إقلاع اقلاع
shell-session-power-off-keywords = إيقاف ايقاف التشغيل إطفاء اطفاء إغلاق اغلاق الجهاز

## Launcher: windows, files and controls

shell-window-workspace = مساحة العمل { $workspace }
shell-window-workspace-on-output = مساحة العمل { $workspace } · { $output }
shell-window-workspace-unavailable = مساحة العمل غير متاحة
shell-window-switch = الانتقال إلى النافذة
shell-window-launch-application = تشغيل التطبيق
shell-window-description = نافذة · { $workspace } · { $application }
shell-window-description-place = نافذة · { $workspace }
shell-files-index-partial = فهرس الملفات جزئي (بلغ الفحص حده الأقصى)
shell-files-locations-unreadable = تعذّرت قراءة بعض مواقع البحث
shell-files-top-matches = تُعرض الملفات الأعلى ترتيبًا.
shell-files-folder-in = مجلد · { $parent }
shell-files-file-in = ملف · { $parent }
shell-files-copy-path = نسخ المسار
shell-files-open-folder = فتح المجلد الحاوي
shell-files-open-with = فتح باستخدام…
shell-files-quick-look = معاينة سريعة
shell-control-description = الإعدادات وعناصر التحكم
shell-control-wifi = شبكات Wi-Fi
shell-control-sound = الصوت ومستواه
shell-control-notifications = الإشعارات وعدم الإزعاج
shell-control-settings = إعدادات Canopa
shell-control-clear-history = مسح سجل المشغّل
shell-control-bluetooth = أجهزة Bluetooth
shell-control-power = الطاقة والسطوع
shell-control-wifi-keywords = واي فاي وايفاي شبكة شبكات لاسلكي إنترنت انترنت اتصال
shell-control-sound-keywords = صوت الصوت مكبر سماعة سماعات ميكروفون كتم إخراج إدخال
shell-control-notifications-keywords = إشعارات اشعارات تنبيهات عدم الإزعاج الازعاج مركز
shell-control-settings-keywords = إعدادات اعدادات تفضيلات ضبط سطح المكتب
shell-control-clear-history-keywords = سجل مسح حذف نسيان الأخيرة
shell-control-bluetooth-keywords = بلوتوث سماعة سماعات إقران اقران اتصال أجهزة
shell-control-power-keywords = طاقة الطاقة سطوع إضاءة اضاءة بطارية أداء توفير وضع
shell-settings-page = صفحة إعدادات
shell-settings-page-label = إعدادات { $page }
shell-settings-not-installed = إعدادات Canopa غير مثبّتة
shell-settings-pages-timed-out = لم تعرض إعدادات Canopa قائمة صفحاتها في الوقت المحدد
shell-settings-pages-failed = تعذّر على إعدادات Canopa عرض قائمة صفحاتها
shell-settings-pages-too-large = قائمة صفحات الإعدادات كبيرة جدًا
shell-settings-pages-invalid = قائمة صفحات الإعدادات غير صالحة
shell-settings-no-such-page = لا توجد هذه الصفحة في الإعدادات

## Launcher: calculator, characters and extensions

shell-calculator-too-long = لا يمكن أن تتجاوز العمليات الحسابية { $bytes } بايت
shell-calculator-target-unit = اختر وحدة هدف مدعومة
shell-calculator-amount = أدخل مقدارًا رقميًا كاملًا
shell-calculator-source-unit = اختر وحدة مصدر مدعومة
shell-calculator-dimensions = تقيس هاتان الوحدتان كميتين مختلفتين
shell-calculator-incomplete = أدخل عملية حسابية كاملة أو تحويل وحدات كاملًا
shell-calculator-no-result-in-unit = ليس للعملية ناتج حقيقي محدود بالوحدة المطلوبة
shell-calculator-no-result = ليس للعملية ناتج حقيقي محدود
shell-calculator-description = الآلة الحاسبة · { $query }
shell-calculator-copy-result = نسخ الناتج
shell-calculator-failed = الآلة الحاسبة: { $error } (تتطلب qalc)
shell-characters-help = ابحث بالاسم أو بكلمة مفتاحية · Enter للنسخ
shell-provider-unavailable = الملف التنفيذي للمزوّد غير متاح
shell-provider-io-unavailable = إدخال المزوّد أو إخراجه غير متاح
shell-provider-io-failed = فشل إدخال المزوّد أو إخراجه
shell-provider-output-too-large = تجاوز إخراج المزوّد 256 KiB
shell-provider-process-failed = فشلت عملية المزوّد
shell-provider-exit-failed = انتهى المزوّد بخطأ
shell-provider-timed-out = انتهت مهلة المزوّد
shell-extension-web = الويب
shell-extension-date-time = التاريخ والوقت
shell-extension-web-search = الويب · { $keyword }
shell-extension-duplicate-keyword = كلمة مفتاحية مكررة لامتداد: { $keyword }
shell-extension-duplicate-search = كلمة مفتاحية مكررة لبحث: { $keyword }
shell-extension-web-description = الصق عنوان URL يبدأ بـ HTTP(S)، أو استخدم الكلمة المفتاحية للبحث. لا تعمل إجراءات المتصفح إلا عند تحديدها.
shell-extension-date-time-description = التواريخ المحلية والمناطق الزمنية وطوابع Unix الزمنية. جرّب بالإنجليزية time in Tokyo أو 90 days from today أو timestamp now.
shell-extension-configured-description = امتداد تنفيذي مضاف في الإعدادات. تظهر إجراءاته هنا بعد أن يعيد نتائج.
shell-extension-open-in-browser = فتح في المتصفح
shell-extension-copy-url = نسخ عنوان URL
shell-extension-search-web = البحث في الويب: { $query }
shell-extension-web-result = فتح في المتصفح الافتراضي · لا تُرسل الطلبات إلا عند التحديد
shell-extension-time-in = الوقت في { $zone }
shell-extension-unix-timestamp = طابع Unix الزمني · بالثواني
shell-extension-timestamp-to-utc = من طابع Unix الزمني إلى UTC
shell-extension-date-to-timestamp = من تاريخ إلى طابع Unix الزمني · بالثواني
shell-extension-calendar-date = تاريخ في التقويم · المنطقة الزمنية المحلية

## Launcher: clipboard history and snippets

shell-clipboard-copy = نسخ
shell-clipboard-remove = إزالة من السجل
shell-clipboard-recent-copy = نسخة حديثة
shell-clipboard-formatted-copy = نسخة منسّقة
shell-clipboard-files-named = { $more ->
    [zero] { $name }
    [one] { $name } وملف آخر
    [two] { $name } وملفان آخران
    [few] { $name } و{ $more } ملفات أخرى
    [many] { $name } و{ $more } ملفًا آخر
   *[other] { $name } و{ $more } ملف آخر
}
shell-clipboard-unavailable = سجل الحافظة غير متاح: { $error }
shell-clipboard-copy-failed = تعذّر نسخ هذا العنصر إلى الحافظة
shell-clipboard-cli-off = سجل الحافظة متوقف
shell-clipboard-cli-unknown = لا يوجد عنصر { $id } في سجل الحافظة
shell-clipboard-cli-no-type = لا يحتوي العنصر { $id } في سجل الحافظة على بيانات { $mime }
shell-clipboard-save-as-snippet = حفظ كمقتطف…
shell-clipboard-image = صورة
shell-clipboard-image-named = صورة { $description }
shell-clipboard-image-description = { $format } · { $width } × { $height }
shell-clipboard-clear-history = مسح سجل الحافظة
shell-clipboard-clear = مسح السجل
shell-clipboard-turn-off = إيقاف سجل الحافظة
shell-clipboard-turn-on = تفعيل سجل الحافظة
shell-clipboard-keep-recent = الاحتفاظ بالنسخ الحديثة لهذه الجلسة
shell-clipboard-rename-snippet = إعادة تسمية المقتطف…
shell-clipboard-delete-snippet = حذف المقتطف
shell-clipboard-new-snippet = مقتطف جديد من الحافظة
shell-clipboard-name-snippet = تسمية المقتطف…
shell-clipboard-loading = جارٍ تحميل تفضيلات الحافظة…
shell-clipboard-history-off = السجل متوقف · اكتب snip لعرض المقتطفات المحفوظة
shell-clipboard-recording-text = يُسجَّل النص والملفات · Enter للنسخ · Tab للإجراءات
shell-clipboard-recording-text-images = يُسجَّل النص والملفات والصور · Enter للنسخ · Tab للإجراءات
shell-clipboard-snippets-help = المقتطفات المحفوظة · Enter للنسخ · Tab لإعادة التسمية أو الحذف
shell-clipboard-help = Enter للنسخ · Tab للإجراءات
shell-clipboard-save-snippet-named = حفظ المقتطف «{ $name }»
shell-clipboard-save-snippet = حفظ المقتطف
shell-clipboard-entry-gone = لم يعد عنصر الحافظة هذا متاحًا
shell-clipboard-copy-text-first = انسخ نصًا لا يتجاوز 16 KiB قبل إنشاء مقتطف
shell-clipboard-saving = جارٍ حفظ تغيير في الحافظة
shell-clipboard-preferences-unavailable = تفضيلات الحافظة غير متاحة
shell-clipboard-save-stopped = توقف حفظ الحافظة
shell-clipboard-preferences-stopped = توقف قارئ تفضيلات الحافظة
shell-history-unreadable = تعذّرت قراءة سجل المشغّل
shell-history-invalid = سجل المشغّل غير صالح
shell-history-unsaved = تعذّر حفظ سجل المشغّل
shell-history-unavailable = عملية سجل المشغّل غير متاحة
shell-history-busy = سجل المشغّل مشغول

## Panel providers

shell-provider-event-timed-out = لم يستجب المزوّد «{ $provider }» في الوقت المحدد
shell-provider-not-configured = المزوّد «{ $provider }» غير معدّ
shell-provider-not-available = المزوّد «{ $provider }» غير متاح
shell-provider-launch-failed = تعذّر تشغيل المزوّد «{ $provider }»: { $error }
shell-provider-handshake-timed-out = لم يبدأ المزوّد «{ $provider }» في الوقت المحدد
shell-config-notice-construction = تعذّر على Shell إنشاء الوحدات المحددة في الإعدادات
shell-launcher-search-in = البحث في
