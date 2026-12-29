# Canopa Files.
# Arabic translation: machine-assisted, needs review.

## Commands: toolbar buttons, menu items, shortcut names (src/interface.rs)

files-command-back = رجوع
files-command-forward = تقدّم
files-command-parent = المجلد الأصل
files-command-enter-folder = دخول المجلد
files-command-open = فتح التحديد
files-command-quick-look = نظرة سريعة
files-command-search = البحث في أسماء الملفات
files-command-search-subfolders = تضمين المجلدات الفرعية في البحث
files-command-stop-search = إيقاف البحث
files-command-more-search-results = المزيد من نتائج البحث
files-command-reveal-search-result = عرض في المجلد الحاوي
files-command-search-problems = مواقع بحث تتعذّر قراءتها
files-command-location-focus = تعديل الموقع
files-command-refresh = تحديث
files-command-show-hidden = إظهار الملفات المخفية
files-command-select-all = تحديد الكل
files-command-new-folder = مجلد جديد
files-command-open-terminal = فتح في الطرفية
files-command-rename = إعادة التسمية
files-command-trash = نقل إلى سلة المهملات
files-command-delete-permanently = حذف نهائي
files-command-show-recent = الملفات الحديثة
files-command-show-trash = فتح سلة المهملات
files-command-connect-to-server = الاتصال بخادم…
files-command-undo = تراجع
files-command-copy = نسخ
files-command-cut = قص
files-command-paste = لصق
files-command-columns = عرض الأعمدة
files-command-list = عرض القائمة
files-command-icons = عرض الأيقونات
files-command-new-tab = لسان جديد
files-command-new-window = نافذة جديدة
files-command-close-tab = إغلاق اللسان
files-command-next-tab = اللسان التالي
files-command-previous-tab = اللسان السابق
files-command-move-tab-left = نقل اللسان إلى اليسار
files-command-move-tab-right = نقل اللسان إلى اليمين
files-command-move-tab-to-window = نقل اللسان إلى نافذة جديدة
files-command-operations = العمليات
files-command-recovery = الاسترداد
files-command-custom-actions = إجراءات مخصصة
files-command-preferences = التفضيلات
files-command-bookmark-folder = إضافة إشارة مرجعية لهذا المجلد

## Built-in places in the sidebar

files-place-recent = الحديثة
files-place-home = المجلد الرئيسي
files-place-desktop = سطح المكتب
files-place-documents = المستندات
files-place-downloads = التنزيلات
files-place-pictures = الصور
files-place-music = الموسيقى
files-place-videos = الفيديو
files-place-templates = القوالب
files-place-public = عام
files-place-filesystem = نظام الملفات
files-place-trash = سلة المهملات
files-place-recovery = الاسترداد

## Thumbnail and icon size choices (Preferences)

files-thumbnails-local = الملفات المحلية فقط
files-thumbnails-always = كل الملفات
files-thumbnails-never = أبدًا
files-preferences-icon-pixels = { $pixels } بكسل

## Toolbar and location bar

files-toolbar-search = بحث
files-toolbar-terminal = الطرفية
files-toolbar-actions = الإجراءات
files-toolbar-places = الأماكن
files-location = الموقع
files-crumb-current-description = المجلد الحالي. نشّطه لتعديل الموقع

## Shared window chrome

files-close-window = إغلاق النافذة

## Browser window

files-toolbar = شريط الأدوات
files-tabs = الألسنة
files-tab-close = إغلاق { $folder }
files-sidebar = الشريط الجانبي
files-view = العرض
files-configuration-not-applied = لم تُطبَّق الإعدادات: { $error }
files-view-preferences-not-saved = لم تُحفظ تفضيلات العرض: { $error }
files-retry = إعادة المحاولة
files-close = إغلاق
files-searching-filenames = جارٍ البحث…
files-no-matching-filenames = لا توجد عناصر مطابقة
files-empty-folder = مجلد فارغ
files-loading-folder = جارٍ تحميل المجلد…
files-folder-unavailable = المجلد غير متاح
files-search-results = نتائج البحث
files-column-view = عرض الأعمدة
files-list-view = عرض القائمة
files-icon-view = عرض الأيقونات
files-view-current = العرض: { $view }
files-view-columns = أعمدة
files-view-list = قائمة
files-view-icons = أيقونات
files-status-items = { $count ->
    [zero] لا عناصر
    [one] عنصر واحد
    [two] عنصران
    [few] { $count } عناصر
    [many] { $count } عنصرًا
   *[other] { $count } عنصر
}
files-folder-items-at-least = { $count } من العناصر على الأقل
files-folder-empty = فارغ
files-status-results = { $count ->
    [zero] لا نتائج
    [one] نتيجة واحدة
    [two] نتيجتان
    [few] { $count } نتائج
    [many] { $count } نتيجة
   *[other] { $count } نتيجة
}
files-status-inspected = المفحوص: { $count }
files-status-selected = المحدد: { $count }
files-status-selected-size = المحدد: { $count } ({ $size })
files-status-selected-folder = «{ $name }» · { $kind }
files-status-selected-file = «{ $name }» · { $kind } · { $size }
files-status-stopping = جارٍ الإيقاف…
files-status-searching = جارٍ البحث…
files-status-stopped = توقف
files-status-more-results = تتوفر نتائج أخرى
files-announce-items-selected = { $count ->
    [zero] لا عناصر، المحدد: { $selected }
    [one] عنصر واحد، المحدد: { $selected }
    [two] عنصران، المحدد: { $selected }
    [few] { $count } عناصر، المحدد: { $selected }
    [many] { $count } عنصرًا، المحدد: { $selected }
   *[other] { $count } عنصر، المحدد: { $selected }
}
files-announce-results = { $count ->
    [zero] لا نتائج
    [one] نتيجة واحدة
    [two] نتيجتان
    [few] { $count } نتائج
    [many] { $count } نتيجة
   *[other] { $count } نتيجة
}
files-announce-results-selected = { $count ->
    [zero] لا نتائج، المحدد: { $selected }
    [one] نتيجة واحدة، المحدد: { $selected }
    [two] نتيجتان، المحدد: { $selected }
    [few] { $count } نتائج، المحدد: { $selected }
    [many] { $count } نتيجة، المحدد: { $selected }
   *[other] { $count } نتيجة، المحدد: { $selected }
}
files-announce-results-stopped = { $count ->
    [zero] لا نتائج، توقف البحث
    [one] نتيجة واحدة، توقف البحث
    [two] نتيجتان، توقف البحث
    [few] { $count } نتائج، توقف البحث
    [many] { $count } نتيجة، توقف البحث
   *[other] { $count } نتيجة، توقف البحث
}
files-announce-results-stopped-selected = { $count ->
    [zero] لا نتائج، توقف البحث، المحدد: { $selected }
    [one] نتيجة واحدة، توقف البحث، المحدد: { $selected }
    [two] نتيجتان، توقف البحث، المحدد: { $selected }
    [few] { $count } نتائج، توقف البحث، المحدد: { $selected }
    [many] { $count } نتيجة، توقف البحث، المحدد: { $selected }
   *[other] { $count } نتيجة، توقف البحث، المحدد: { $selected }
}

## Search bar

files-search-include-subfolders = تضمين المجلدات الفرعية
files-search-filters = مرشّحات البحث
files-search-kind = النوع
files-search-kind-any = أي نوع
files-search-kind-folders = المجلدات
files-search-kind-documents = المستندات
files-search-kind-images = الصور
files-search-kind-audio = الصوت
files-search-kind-video = الفيديو
files-search-kind-archives = الأرشيفات
files-search-date = تاريخ التعديل
files-search-date-any = أي وقت
files-search-date-today = اليوم
files-search-date-week = الأسبوع الماضي
files-search-date-month = الشهر الماضي
files-search-date-year = السنة الماضية
files-search-size = الحجم
files-search-size-any = أي حجم
files-search-size-small = أقل من 1 MiB
files-search-size-medium = من 1 إلى 100 MiB
files-search-size-large = أكثر من 100 MiB
files-search-contents = البحث في المحتويات
files-search-recent = البحث في الملفات الحديثة
files-search-stop = إيقاف
files-search-in = البحث في { $folder }
files-search-close = إغلاق البحث
files-search-more = المزيد من النتائج
files-search-reveal = عرض في المجلد
files-search-unreadable-details = تعذّرت قراءة { $count } · التفاصيل
files-search-unreadable-hide = تعذّرت قراءة { $count } · إخفاء
files-search-failure = { $location }: { $error }
files-this-folder = هذا المجلد
files-view-options-title = خيارات العرض

## Preferences window: pages and status line

files-preferences-page-views = العرض
files-preferences-page-toolbar = شريط الأدوات
files-preferences-page-locations = الشريط الجانبي
files-preferences-page-shortcuts = الاختصارات
files-preferences-status-initial = تسري التغييرات فور إجرائها على كل نوافذ تطبيق الملفات.
files-preferences-too-many-locations = الحد الأقصى المدعوم هو 256 موقعًا.
files-preferences-column-width-invalid = يجب أن يكون عرض العمود عددًا صحيحًا من 160 إلى 640.
files-preferences-bookmark-path-invalid = تحتاج الإشارة المرجعية إلى مسار محلي مطلق أو مسار يبدأ بالرمز ~/ أو عنوان URI لملف محلي.
files-preferences-shortcut-invalid = { $command }: { $error }
files-preferences-field-too-long = الحد الأقصى لهذا الحقل بالبايت: { $max }.
files-preferences-location-required = يجب أن يبقى حقل الموقع متاحًا.
files-preferences-recording = اضغط اختصارًا. Escape للإلغاء، وBackspace لتعطيل هذا الأمر.
files-preferences-recording-cancelled = أُلغي تسجيل الاختصار.
files-preferences-wait = انتظر حتى ينتهي تغيير الإعدادات.
files-preferences-another-change = ما زال تغيير آخر في الإعدادات قيد التنفيذ.
files-preferences-worker-unavailable = معالجة الإعدادات غير متاحة.
files-preferences-worker-stopped = توقفت معالجة الإعدادات قبل أن ترد.
files-preferences-saving = جارٍ الحفظ…
files-preferences-reloading = جارٍ إعادة التحميل…
files-preferences-saved = تم الحفظ. تسري التغييرات على كل نوافذ تطبيق الملفات.
files-preferences-reloaded = أُعيد تحميل التفضيلات المشتركة لتطبيق الملفات.

## Preferences window: controls

files-preferences-subtitle = اختر مظهر تطبيق الملفات وسلوكه.
files-preferences-read-only = الإعدادات الافتراضية المضمّنة للقراءة فقط. شغّل تطبيق الملفات بملف إعدادات قابل للكتابة لحفظ التفضيلات.
files-preferences-changed-outside = تغيّرت الإعدادات خارج هذا المحرر. احتُفظ بمسودتك؛ اختر «إعادة التحميل» لتحميل النسخة الجديدة قبل الحفظ.
files-preferences-discard-question = هل تريد تجاهل تغييرات التفضيلات غير المحفوظة؟
files-preferences-reload-question = هل تريد إعادة التحميل وتجاهل تغييرات التفضيلات غير المحفوظة؟
files-preferences-keep-editing = متابعة التعديل
files-preferences-discard = تجاهل
files-preferences-reload = إعادة التحميل
files-preferences-pending = اضغط Enter لتطبيق القيمة المكتوبة.
files-preferences-keys = من Alt+1 إلى Alt+4 للصفحات · Ctrl+S للحفظ · Ctrl+R لإعادة التحميل
files-preferences-default-view = العرض الافتراضي
files-preferences-sort-by = ترتيب حسب
files-preferences-descending = ترتيب عكسي
files-preferences-list-view = عرض القائمة
files-preferences-column-width = عرض العمود
files-preferences-column-width-range = من 160 إلى 640 بكسل
files-column-narrower = أعمدة أضيق
files-column-wider = أعمدة أوسع
files-preferences-list-details = التفاصيل المعروضة
files-preferences-modified-date = وقت التعديل
files-preferences-thumbnails = الصور المصغّرة
files-preferences-icon-size = حجم الأيقونات
files-preferences-views-note = ترث المجلدات هذه الإعدادات ما لم تكن لها خيارات عرض خاصة.
files-preferences-thumbnails-note = يتخطى خيار «الملفات المحلية فقط» مشاركات الشبكة والوسائط القابلة للإزالة.
files-preferences-location-field = حقل الموقع
files-preferences-view-button = العرض
files-preferences-toolbar-action = إجراء: { $name }
files-preferences-earlier = تقديم
files-preferences-later = تأخير
files-preferences-remove = إزالة
files-preferences-find-command-to-add = ابحث عن أمر لإضافته
files-preferences-add-item = إضافة { $item }
files-preferences-toolbar-footer = يبقى حقل الموقع متاحًا. تظهر الإجراءات المخصصة التي حددت مكانها مرة واحدة، وتبقى إجراءات شريط الأدوات الأخرى في صفها المنفصل.
files-preferences-sidebar-auto = تلقائي
files-preferences-sidebar-always = عند توفر المساحة
files-preferences-sidebar-never = مخفي
files-preferences-locations-and-bookmarks = المواقع والإشارات المرجعية
files-preferences-bookmark-name = اسم الإشارة المرجعية
files-preferences-bookmark-folder = المجلد (مسار مطلق أو مسار يبدأ بالرمز ~/ أو عنوان URI لملف محلي)
files-preferences-add-bookmark = إضافة إشارة مرجعية…
files-preferences-locations-footer = تبقى الإشارات المرجعية للمجلدات المفقودة. عندما تضيق النافذة عن الشريط الجانبي، يعرض خيار «الأماكن…» في قائمة شريط الأدوات الأماكن نفسها.
files-preferences-toolbar-preview = معاينة شريط الأدوات
files-preferences-add-button = إضافة زر…
files-preferences-show-sidebar = إظهار الشريط الجانبي
files-preferences-places = الأماكن في الشريط الجانبي حسب ترتيبها. الإشارات المرجعية أماكن تضيفها لمجلداتك.
files-preferences-add-place = إضافة مكان…
files-preferences-no-shortcut = بلا اختصار
files-preferences-record-for = تسجيل اختصار للأمر { $command }
files-preferences-reset-for = استعادة الاختصار الافتراضي للأمر { $command }
files-preferences-find-command = ابحث عن أمر
files-preferences-command-shortcuts = اختصارات { $command }
files-preferences-shortcuts-field = الاختصارات (الفاصل بينها «;»، واتركه فارغًا للتعطيل)
files-preferences-record = تسجيل…
files-preferences-use-defaults = استخدام الافتراضي
files-preferences-shortcuts-footer = تبقى مفاتيح التحديد والتركيز والكتابة متاحة. يتحقق الحفظ من التعارض مع كل الأوامر والإجراءات المخصصة.

## File listing: columns and kinds

files-column-name = الاسم
files-column-size = الحجم
files-column-modified = تاريخ التعديل
files-column-kind = النوع
files-column-name-sorted-by = الاسم  ·  الترتيب حسب { $field }
files-sort-by-heading = ترتيب حسب { $field }
files-tree-expand = فتح { $name } في مكانه
files-tree-collapse = إغلاق { $name }
files-kind-link = رابط
files-kind-link-to-folder = رابط إلى مجلد
files-kind-folder = مجلد
files-kind-file = ملف
files-kind-extension = ملف { $extension }
files-row-modified = تاريخ التعديل { $date }
files-row-hidden = مخفي

## Window titles

files-window-title = { $title } — ملفات Canopa
files-choose-folder = اختيار مجلد
files-recover-copy-title = استرداد نسخة
files-restore-to-folder-title = الاستعادة إلى مجلد
files-transfer-details-title = تفاصيل النقل
files-custom-actions-title = الإجراءات المخصصة
files-title-search = بحث: { $query } في { $folder }
files-title-searching = جارٍ البحث: { $query } في { $folder }
files-title-search-stopping = جارٍ إيقاف البحث: { $query } في { $folder }
files-title-search-stopped = توقف البحث: { $query } في { $folder }
files-operations-save-before-closing = احفظ نتيجة العملية قبل إغلاق النافذة الأخيرة.

## Actions menu (toolbar menu and context menu)

files-menu-open = فتح
files-menu-open-with = فتح باستخدام
files-menu-open-in-new-tab = فتح في لسان جديد
files-menu-duplicate-tab = تكرار اللسان
files-menu-close-other-tabs = إغلاق الألسنة الأخرى
files-menu-new-folder = مجلد جديد…
files-menu-new-folder-short = مجلد جديد
files-menu-new-document = مستند جديد
files-menu-new-document-empty = مستند فارغ
files-menu-templates-folder = فتح مجلد القوالب
files-menu-rename = إعادة التسمية…
files-menu-delete-permanently = حذف نهائي…
files-menu-compress = ضغط…
files-menu-extract-here = استخراج هنا
files-menu-extract-to = استخراج إلى…
files-menu-edit-custom-actions = تعديل الإجراءات المخصصة…
files-menu-preferences = التفضيلات…
files-menu-bookmark-folder = إضافة إشارة مرجعية لهذا المجلد…
files-menu-locations = الأماكن
files-menu-view-options = خيارات العرض…
files-menu-other-application = تطبيق آخر…
files-menu-default-application = { $application } (الافتراضي)

## Shortcut hints in menus, joined with "+" (Ctrl+Shift+N)

files-key-ctrl = Ctrl
files-key-shift = Shift
files-key-alt = Alt
files-key-super = Super
files-key-enter = Enter
files-key-space = Space
files-key-delete = Delete
files-key-backspace = Backspace
files-key-escape = Esc
files-key-tab = Tab
files-key-page-up = Page Up
files-key-page-down = Page Down
files-action-not-applicable = لا ينطبق { $action } على هذا التحديد.

## Devices: removal and menu items ($device is a device name)

files-device-power-off = إيقاف التشغيل
files-device-eject = إخراج
files-device-unmount = فصل
files-device-open-named = فتح { $device }
files-device-mount-named = وصل { $device }
files-device-power-off-named = إيقاف تشغيل { $device }
files-device-eject-named = إخراج { $device }
files-device-unmount-named = فصل { $device }

## Devices: sidebar and requests

files-devices = الأجهزة
files-devices-unavailable = الأجهزة غير متاحة.
files-devices-error = الأجهزة: { $error }
files-cancel = إلغاء
files-review = مراجعة
files-open-folder = فتح المجلد
files-device-cancelling = جارٍ الإلغاء…
files-device-needs-decision = يحتاج إلى قرار
files-device-mounting = جارٍ الوصل…
files-device-powering-off = جارٍ إيقاف التشغيل…
files-device-ejecting = جارٍ الإخراج…
files-device-unmounting = جارٍ الفصل…
files-device-connecting = جارٍ الاتصال…
files-device-mounted = تم الوصل
files-device-connected = تم الاتصال
files-device-connected-remote = تم الاتصال دون مجلد محلي: خدمة FUSE الخاصة بنظام GVFS (gvfsd-fuse) لا تعمل، لذا تتوفر قائمة للقراءة فقط
files-device-removed = تمت الإزالة
files-device-cancelled = أُلغي
files-device-failed = تعذّر الإنهاء: { $error }
files-device-finished = انتهى

## New folder and Rename dialog

files-new-folder-name = مجلد جديد
files-create = إنشاء
files-name-full-name = الاسم الكامل
files-name-folder-name = اسم المجلد
files-new-document-title = مستند جديد
files-new-document-name = مستند جديد
files-name-document-name = اسم المستند
files-name-taken = يوجد في هذا المجلد عنصر بهذا الاسم.
files-open-terminal-failed = تعذّر فتح طرفية: { $error }
files-name-invalid = أدخل اسمًا واحدًا دون شرطة مائلة. الاسمان . و .. محجوزان.
files-name-dialog-failed = تعذّر فتح مربع حوار الاسم.
files-rename-worker-stopped = توقفت معالجة العمليات قبل تحضير إعادة التسمية.
files-operation-queue-unavailable = طابور العمليات غير متاح.
files-accepting-operation = جارٍ قبول العملية…
files-home-path = المجلد الرئيسي › { $path }

## Permanent deletion confirmation

files-delete-title = هل تريد الحذف نهائيًا؟
files-delete-title-empty-trash = هل تريد إفراغ سلة المهملات؟
files-delete-title-no-trash = يتعذّر النقل إلى سلة المهملات
files-delete-one = سيُحذف «{ $name }» فورًا. لا يمكن التراجع عن ذلك.
files-delete-cannot-undo = سيُحذف فورًا ولا يمكن التراجع عن ذلك.
files-delete-many = { $count ->
    [one] سيُحذف عنصر واحد فورًا. لا يمكن التراجع عن ذلك.
    [two] سيُحذف عنصران فورًا. لا يمكن التراجع عن ذلك.
    [few] ستُحذف { $count } عناصر فورًا. لا يمكن التراجع عن ذلك.
    [many] سيُحذف { $count } عنصرًا فورًا. لا يمكن التراجع عن ذلك.
   *[other] سيُحذف { $count } عنصر فورًا. لا يمكن التراجع عن ذلك.
}
files-delete-no-trash-one = يوجد «{ $name }» على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقله إليها. هل تريد حذفه نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
files-delete-no-trash-many = { $count ->
    [one] يوجد عنصر واحد على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقله إليها. هل تريد حذفه نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
    [two] يوجد عنصران على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقلهما إليها. هل تريد حذفهما نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
    [few] توجد { $count } عناصر على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقلها إليها. هل تريد حذفها نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
    [many] يوجد { $count } عنصرًا على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقلها إليها. هل تريد حذفها نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
   *[other] يوجد { $count } عنصر على وحدة تخزين ليست فيها سلة مهملات صالحة للاستخدام، لذا يتعذّر نقلها إليها. هل تريد حذفها نهائيًا بدلًا من ذلك؟ لا يمكن التراجع عن ذلك.
}
files-delete-empty-trash = { $count ->
    [one] هل تريد حذف العنصر الوحيد في سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
    [two] هل تريد حذف العنصرين الموجودين في سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
    [few] هل تريد حذف كل ما في سلة المهملات ({ $count } عناصر) نهائيًا؟ لا يمكن التراجع عن ذلك.
    [many] هل تريد حذف كل ما في سلة المهملات ({ $count } عنصرًا) نهائيًا؟ لا يمكن التراجع عن ذلك.
   *[other] هل تريد حذف كل ما في سلة المهملات ({ $count } عنصر) نهائيًا؟ لا يمكن التراجع عن ذلك.
}
files-delete-empty-main-trash = { $count ->
    [one] هل تريد حذف العنصر الوحيد في سلة المهملات الرئيسية نهائيًا؟ لا يمكن التراجع عن ذلك.
    [two] هل تريد حذف العنصرين الموجودين في سلة المهملات الرئيسية نهائيًا؟ لا يمكن التراجع عن ذلك.
    [few] هل تريد حذف كل ما في سلة المهملات الرئيسية ({ $count } عناصر) نهائيًا؟ لا يمكن التراجع عن ذلك.
    [many] هل تريد حذف كل ما في سلة المهملات الرئيسية ({ $count } عنصرًا) نهائيًا؟ لا يمكن التراجع عن ذلك.
   *[other] هل تريد حذف كل ما في سلة المهملات الرئيسية ({ $count } عنصر) نهائيًا؟ لا يمكن التراجع عن ذلك.
}
files-delete-from-trash-one = هل تريد حذف «{ $name }» من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
files-delete-from-trash-many = { $count ->
    [one] هل تريد حذف عنصر واحد من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
    [two] هل تريد حذف عنصرين من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
    [few] هل تريد حذف { $count } عناصر من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
    [many] هل تريد حذف { $count } عنصرًا من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
   *[other] هل تريد حذف { $count } عنصر من سلة المهملات نهائيًا؟ لا يمكن التراجع عن ذلك.
}
files-empty-trash = إفراغ سلة المهملات
files-delete-items = { $count ->
    [one] حذف عنصر واحد
    [two] حذف عنصرين
    [few] حذف { $count } عناصر
    [many] حذف { $count } عنصرًا
   *[other] حذف { $count } عنصر
}
files-confirmation-failed = تعذّر فتح نافذة التأكيد.

## Dates

files-date-time = { $date } · { $time }
files-date-today = اليوم، { $time }
files-date-yesterday = أمس، { $time }
files-date-this-year = { $date }، { $time }
files-unknown = غير معروف

## Operation questions: conflicts and Undo decisions

files-question-undo = يحتاج التراجع إلى قرار
files-question-recovery = تحتاج نسخة الاسترداد إلى قرار
files-question-folder-conflict = تعارض مجلدات
files-question-file-conflict = تعارض ملفات
files-question-destination-unavailable = الوجهة غير متاحة
files-question-space = لا توجد مساحة كافية
files-question-file-size = الملف أكبر مما يسعه هذا القرص
files-question-failed = تعذّر فتح سؤال العملية. راجع العملية للمحاولة مرة أخرى.
files-conflict-folder-exists = يوجد في الوجهة مجلد باسم «{ $name }».
files-conflict-item-exists = يوجد في الوجهة عنصر باسم «{ $name }».
files-conflict-merge-explanation = يجمع «دمج» محتويات المجلدين ويسألك عن كل تعارض. يعيد «الاحتفاظ بكليهما» تسمية المجلد الوارد. يتركه «تخطي» كما هو.
files-conflict-recovery-explanation = ينسخ «الاحتفاظ بكليهما» العنصر المحفوظ باسم جديد. يترك «تخطي» العنصرين كما هما.
files-conflict-replace-explanation = يحفظ «استبدال» الملف الموجود لإتاحة التراجع. يعيد «الاحتفاظ بكليهما» تسمية الملف الوارد. يترك «تخطي» الملفين كما هما.
files-conflict-kind-explanation = هذا الاسم مستخدم لعنصر من نوع مختلف. يعطي «الاحتفاظ بكليهما» العنصر الوارد اسمًا آخر. يترك «تخطي» العنصرين كما هما.
files-conflict-saved-version = النسخة المحفوظة في الاسترداد
files-conflict-incoming = الوارد
files-conflict-existing = الموجود
files-conflict-replace = استبدال
files-conflict-merge = دمج
files-conflict-keep-both = الاحتفاظ بكليهما
files-conflict-skip = تخطي
files-conflict-apply-folders = تطبيق على بقية تعارضات المجلدات
files-conflict-apply-files = تطبيق على بقية تعارضات الملفات
files-transfer-paused = النقل متوقف مؤقتًا
files-transfer-unavailable-explanation = أعد إتاحة الوصول إلى الوجهة ثم اختر «إعادة المحاولة». يُبقي «إلغاء» الملفات المصدر التي لم تكتمل.
files-transfer-not-started = لم يُكتب أي شيء بعد
files-transfer-space-explanation = يحتاج هذا إلى { $needed }، والمتاح { $available } فقط. وفّر بعض المساحة ثم اختر «إعادة المحاولة».
files-transfer-file-size-explanation = حجم «{ $name }» هو { $size }. يستخدم هذا القرص تنسيق FAT الذي لا يتسع لملف يزيد حجمه على 4 GiB.
files-transfer-start-anyway = البدء على أي حال
files-destination = الوجهة
files-system-details = تفاصيل النظام · { $details }
files-kind-special = عنصر خاص
files-entry-metadata = { $bytes ->
    [zero] { $kind } · { $bytes } بايت
    [one] { $kind } · بايت واحد
    [two] { $kind } · بايتان
    [few] { $kind } · { $bytes } بايتات
    [many] { $kind } · { $bytes } بايتًا
   *[other] { $kind } · { $bytes } بايت
}
    تاريخ التعديل { $modified }
files-entry-metadata-folder = { $kind }
    تاريخ التعديل { $modified }
files-undo-keep-item = الاحتفاظ بالعنصر
files-undo-finish-step = إنهاء الخطوة
files-undo-move-remaining = نقل العناصر المتبقية
files-undo-keep-remaining = الاحتفاظ بالعناصر المتبقية
files-undo-finish-merge = إنهاء هذا الدمج
files-undo-move-to-recovery = نقل العنصر المتغيّر إلى الاسترداد
files-undo-use-saved-version = استخدام النسخة المحفوظة
files-undo-return-item = إرجاع العنصر
files-undo-restore-previous = استعادة الوجهة السابقة
files-undo-restoring-from-trash = جارٍ الاستعادة من سلة المهملات
files-undo-saved-previous = الوجهة السابقة المحفوظة
files-undo-existing-item = العنصر الموجود
files-undo-unavailable = غير متاح · { $error }
files-undo-destination = الوجهة · { $location }
files-undo-return-to = الإرجاع إلى · { $location }
files-undo-explain-current = سيعيد التراجع هذا العنصر إلى اسم مستخدم حاليًا. راجع النسختين قبل الاختيار. يحتفظ «استبدال» بالعنصر المُزاح في الاسترداد، ويعيد «الاحتفاظ بكليهما» العنصر باسم جديد. يُبقي «تخطي» هذه الخطوة متاحة لوقت لاحق.
files-undo-explain-trash = يجب أن يعود عنصر من سلة المهملات إلى اسم مستخدم حاليًا. راجع النسختين. يستعيده «الاحتفاظ بكليهما» باسم آخر، ويُبقيه «تخطي» متاحًا لوقت لاحق.
files-undo-explain-previous-destination = يستعيد التراجع وجهة سابقة محفوظة، لكن اسمها الأصلي مستخدم حاليًا. راجع النسختين. تبقى العناصر المستبدلة محمية في الاسترداد.
files-undo-explain-nonempty-folder = يحتوي هذا المجلد المُنشأ الآن على عمل لاحق. يترك «الاحتفاظ بالعنصر» المجلد ومحتوياته في مكانها وينهي خطوة إنشائه. يُبقي «تخطي» الخطوة متاحة لوقت لاحق.
files-undo-explain-changed-created-folder = تغيّر المجلد المُنشأ أو نُقل أو استُبدل. يترك «الاحتفاظ بالعنصر» العنصر الحالي كما هو وينهي خطوة الإنشاء هذه. يتيح لك «تخطي» اتخاذ القرار لاحقًا.
files-undo-explain-unavailable-created-folder = يتعذّر فحص المجلد المُنشأ. أعد إتاحة موقعه أو الوصول إليه قبل المحاولة مرة أخرى. يترك «إنهاء الخطوة» الملفات كما هي ويتخلى عن خطوة الإزالة هذه، ويُبقيها «تخطي» لوقت لاحق.
files-undo-explain-merge-remainder = بقيت عناصر في الوجهة المدمجة. يتابع «نقل العناصر المتبقية» الإرجاع مع معالجة التعارضات الجديدة. يتركها «الاحتفاظ بالعناصر المتبقية» هنا وينهي هذا الفرع. يتيح لك «تخطي» اتخاذ القرار لاحقًا.
files-undo-explain-merge = نُقل مجلد يستخدمه هذا الدمج الجزئي أو تغيّر أو تعذّر فحصه. أعد إتاحة موقعه الأصلي أو الوصول إليه للمتابعة. يترك «إنهاء هذا الدمج» الملفات في مكانها ويحفظ الوجهات السابقة المحفوظة في الاسترداد. تبقى العناصر التي أُرجعت حيث هي.
files-undo-explain-changed-copy = تغيّر هذا العنصر المنسوخ منذ النسخ. يحفظ «نقل العنصر المتغيّر إلى الاسترداد» محتوياته الأحدث قبل التراجع عن النسخ. يتركه «الاحتفاظ بالعنصر» هنا وينهي خطوة نسخه، ويتيح لك «تخطي» اتخاذ القرار لاحقًا.
files-undo-explain-changed-access = تغيّرت أذونات هذا العنصر مرة أخرى، أو استُبدل العنصر أو تعذّر العثور عليه. يترك «إنهاء الخطوة» أذوناته كما هي، ويتيح لك «تخطي» اتخاذ القرار لاحقًا.
files-undo-explain-changed-retained = تغيّرت النسخة المحفوظة. راجع العنصر المحفوظ والعنصر الحالي قبل اختيار استخدامها. يحفظ «الاحتفاظ بالعنصر» العنصر الحالي وينهي هذه الخطوة، مع إبقاء النسخ المحمية في الاسترداد.
files-undo-explain-changed-move = تغيّر العنصر المنقول أو وجهته. يرجع «إرجاع العنصر» العنصر الحالي الذي راجعته ويحفظ أي وجهة سابقة محفوظة. يترك «الاحتفاظ بالعنصر» العنصر الحالي في مكانه وينهي هذه الخطوة. يُبقيها «تخطي» لوقت لاحق.
files-undo-explain-unavailable-move = يتعذّر فحص العنصر المنقول. أعد إتاحة موقعه أو الوصول إليه قبل المتابعة. لا يرجع «استعادة الوجهة السابقة» إلا تلك النسخة المحفوظة إن كانت متاحة. يترك «إنهاء الخطوة» العنصر المنقول كما هو ويحفظ البيانات المحمية في الاسترداد.
files-undo-explain-unavailable-retained = يتعذّر فحص نسخة سابقة محفوظة. أعد إتاحة موقعها أو الوصول إليها لإعادة المحاولة. لا ينفّذ «إرجاع العنصر» عند ظهوره إلا الإرجاع المتاح. يترك «إنهاء الخطوة» الملفات الحالية كما هي ويُبقي البيانات المحفوظة المحمية في الاسترداد.

## Operation queue messages

files-jobs-admission-full = طابور قبول العمليات ممتلئ أثناء إزالة جهاز. حاول مرة أخرى بعد انتهاء الإزالة.
files-jobs-cancelled-before-start = أُلغيت قبل البدء
files-jobs-startup-stopped = أُوقف بدء العمليات.
files-jobs-queue-full = طابور العمليات غير متاح أو ممتلئ. حاول مرة أخرى.
files-jobs-volume-worker-stopped = توقفت معالجة وحدات التخزين قبل أول فحص لها.
files-jobs-recovery-busy = قارئ الاسترداد غير متاح أو مشغول. حاول مرة أخرى.
files-jobs-interrupted-needs-review = يوجد عمل منقطع يحتاج إلى مراجعة في الاسترداد قبل إجراء تغييرات أخرى.
files-jobs-recovery-cancelled-removal = أُلغي فحص الاسترداد أثناء انتظار إزالة الجهاز.
files-jobs-drag-cancelled-removal = أُلغي تحضير السحب أثناء انتظار إزالة الجهاز.
files-jobs-close-worker-busy = أنهِ العمل الجاري أو ألغه، واستأنف عمليات النقل المتوقفة أو تخلَّ عنها، واحفظ كل النتائج قبل إغلاق معالجة العمليات.
files-jobs-needs-reconciliation = تحتاج عملية إلى تسوية قبل إجراء تغييرات أخرى.
files-jobs-kept-in-recovery = احتُفظ بالعنصر في الاسترداد. العمل المنقطع محفوظ؛ استردّ نسخة عند الحاجة.
files-jobs-rename-batch-done = { $count ->
    [zero] لم تُعَد تسمية أي عنصر.
    [one] أُعيدت تسمية عنصر واحد.
    [two] أُعيدت تسمية عنصرين.
    [few] أُعيدت تسمية { $count } عناصر.
    [many] أُعيدت تسمية { $count } عنصرًا.
   *[other] أُعيدت تسمية { $count } عنصر.
}
files-jobs-rename-batch-partial = العناصر التي أُعيدت تسميتها: { $renamed } من { $total }. العناصر التي احتفظت باسمها: { $failed }؛ { $name }: { $error }
files-jobs-rename-batch-stopped = العناصر التي أُعيدت تسميتها قبل التوقف: { $renamed } من { $total }.
files-jobs-rename-batch-failed = تعذّرت إعادة تسمية { $name }: { $error }
files-jobs-retry-interrupted = إعادة محاولة العملية المنقطعة
files-jobs-journals-rechecked = أُعيد فحص يوميات العمليات المنقطعة.
files-jobs-worker-stopped = توقفت معالجة العمليات على نحو غير متوقع
files-jobs-reconciliation-retained = اكتملت تسوية اليومية؛ احتُفظ بالنتيجة المسجلة
files-jobs-interrupted-steps = عملية نظام الملفات رقم { $operation }: عدد الخطوات المؤكدة الباقية في السجل { $steps }. راجع العمل المكتمل قبل بدء طلب جديد؛ لن يُنفَّذ هذا الطلب المحفوظ مرة أخرى.
files-jobs-interrupted-journal = عملية نظام الملفات رقم { $operation }: عدد الخطوات المؤكدة الباقية في السجل { $steps }، وما زالت يوميتها تحتاج إلى مراجعة في الاسترداد. راجع العمل المكتمل قبل بدء طلب جديد؛ لن يُنفَّذ هذا الطلب المحفوظ مرة أخرى.
files-jobs-interrupted-no-history = عملية نظام الملفات رقم { $operation }: عدد الخطوات المؤكدة الباقية في السجل { $steps }، ولم يعد سجل التراجع عنها متاحًا. راجع العمل المكتمل قبل بدء طلب جديد؛ لن يُنفَّذ هذا الطلب المحفوظ مرة أخرى.
files-jobs-some-work-cannot-continue = يتعذّر حاليًا متابعة بعض العمل المحفوظ: { $error }
files-jobs-transfer-cannot-continue = يتعذّر حاليًا متابعة النقل المحفوظ: { $error }
files-jobs-reconciliation-not-saved = لم تُحفظ نتيجة التسوية: { $error }
files-jobs-result-not-saved = لم تُحفظ النتيجة: { $error }
files-jobs-save-failed = تعذّر حفظ العملية: { $error }
files-undo-outcome = ما تم التراجع عنه: { $reversed } · ما أُبقي: { $kept } · ما تم تخطيه: { $skipped } · خطوات متجاهَلة: { $dismissed } · وجهات سابقة لم تُستعد: { $unrestored } · عناصر لم تُزل: { $unremoved } · المتبقي: { $remaining }
files-undo-outcome-cancelled = { $outcome } · أُلغي

## Operation titles ($name is a file name, $destination a folder name)

files-job-keep-in-recovery = الاحتفاظ بالعنصر { $name } في الاسترداد
files-job-recover = استرداد { $name }
files-job-create-folder = إنشاء المجلد { $name }
files-job-rename = إعادة تسمية { $source } إلى { $destination }
files-job-create-file = إنشاء المستند { $name }
files-job-set-access = تغيير أذونات { $name }
files-job-rename-batch = { $count ->
    [one] إعادة تسمية عنصر واحد
    [two] إعادة تسمية عنصرين
    [few] إعادة تسمية { $count } عناصر
    [many] إعادة تسمية { $count } عنصرًا
   *[other] إعادة تسمية { $count } عنصر
}
files-job-restore = استعادة { $name }
files-job-restore-items = { $count ->
    [one] استعادة عنصر واحد
    [two] استعادة عنصرين
    [few] استعادة { $count } عناصر
    [many] استعادة { $count } عنصرًا
   *[other] استعادة { $count } عنصر
}
files-job-trash = { $count ->
    [one] نقل عنصر واحد إلى سلة المهملات
    [two] نقل عنصرين إلى سلة المهملات
    [few] نقل { $count } عناصر إلى سلة المهملات
    [many] نقل { $count } عنصرًا إلى سلة المهملات
   *[other] نقل { $count } عنصر إلى سلة المهملات
}
files-job-delete = { $count ->
    [one] حذف عنصر واحد نهائيًا
    [two] حذف عنصرين نهائيًا
    [few] حذف { $count } عناصر نهائيًا
    [many] حذف { $count } عنصرًا نهائيًا
   *[other] حذف { $count } عنصر نهائيًا
}
files-job-empty-trash = { $count ->
    [one] إفراغ سلة المهملات (عنصر واحد)
    [two] إفراغ سلة المهملات (عنصران)
    [few] إفراغ سلة المهملات ({ $count } عناصر)
    [many] إفراغ سلة المهملات ({ $count } عنصرًا)
   *[other] إفراغ سلة المهملات ({ $count } عنصر)
}
files-job-delete-from-trash = { $count ->
    [one] حذف عنصر واحد من سلة المهملات نهائيًا
    [two] حذف عنصرين من سلة المهملات نهائيًا
    [few] حذف { $count } عناصر من سلة المهملات نهائيًا
    [many] حذف { $count } عنصرًا من سلة المهملات نهائيًا
   *[other] حذف { $count } عنصر من سلة المهملات نهائيًا
}
files-job-compress = { $count ->
    [one] ضغط عنصر واحد في «{ $name }»
    [two] ضغط عنصرين في «{ $name }»
    [few] ضغط { $count } عناصر في «{ $name }»
    [many] ضغط { $count } عنصرًا في «{ $name }»
   *[other] ضغط { $count } عنصر في «{ $name }»
}
files-job-extract = استخراج «{ $name }»
files-archive-default-name = أرشيف
files-archive-compressed = { $count ->
    [zero] أُنشئ «{ $name }» دون أي مدخلة.
    [one] أُنشئ «{ $name }» وفيه مدخلة واحدة.
    [two] أُنشئ «{ $name }» وفيه مدخلتان.
    [few] أُنشئ «{ $name }» وفيه { $count } مدخلات.
    [many] أُنشئ «{ $name }» وفيه { $count } مدخلة.
   *[other] أُنشئ «{ $name }» وفيه { $count } مدخلة.
}
files-archive-extracted = { $count ->
    [zero] لم تُستخرج أي مدخلة باسم «{ $name }».
    [one] استُخرجت مدخلة واحدة باسم «{ $name }».
    [two] استُخرجت مدخلتان باسم «{ $name }».
    [few] استُخرجت { $count } مدخلات باسم «{ $name }».
    [many] استُخرجت { $count } مدخلة باسم «{ $name }».
   *[other] استُخرجت { $count } مدخلة باسم «{ $name }».
}
files-archive-skipped-unsafe = { $count ->
    [one] جرى تخطي مدخلة واحدة تشير إلى خارج المجلد المستخرج.
    [two] جرى تخطي مدخلتين تشيران إلى خارج المجلد المستخرج.
    [few] جرى تخطي { $count } مدخلات تشير إلى خارج المجلد المستخرج.
    [many] جرى تخطي { $count } مدخلة تشير إلى خارج المجلد المستخرج.
   *[other] جرى تخطي { $count } مدخلة تشير إلى خارج المجلد المستخرج.
}
files-archive-skipped-special = { $count ->
    [one] جرى تخطي عنصر خاص واحد (جهاز أو أنبوب أو مقبس).
    [two] جرى تخطي عنصرين خاصين (أجهزة أو أنابيب أو مقابس).
    [few] جرى تخطي { $count } عناصر خاصة (أجهزة أو أنابيب أو مقابس).
    [many] جرى تخطي { $count } عنصرًا خاصًا (أجهزة أو أنابيب أو مقابس).
   *[other] جرى تخطي { $count } عنصر خاص (أجهزة أو أنابيب أو مقابس).
}
files-archive-cancelled = أُلغيت العملية. لم يُحتفظ بأي شيء.
files-archive-interrupted = انقطعت العملية قبل أن تنتهي. أُزيلت أي نتيجة غير مكتملة.
files-archive-interrupted-kept = انقطعت العملية. تعذّرت إزالة نتيجتها غير المكتملة «{ $name }»: { $error }
files-archive-no-name = لم يُعثر على اسم متاح للنتيجة.
files-archive-changed = تغيّر «{ $name }» أثناء ضغطه.
files-archive-zip-name = يتعذّر تخزين «{ $name }» في أرشيف .zip. اختر تنسيق .tar بدلًا منه.
files-archive-encrypted = هذا الأرشيف مشفّر. الأرشيفات المحمية بكلمة مرور غير مدعومة.
files-archive-unsupported = يستخدم هذا الأرشيف ميزة أو طريقة ضغط غير مدعومة.
files-archive-damaged = الأرشيف تالف أو تنسيقه غير مدعوم.
files-archive-too-many-entries = يتجاوز عدد مدخلات الأرشيف الحد الأقصى: { $limit }.
files-archive-conflict = في الأرشيف مدخلات متعارضة للاسم «{ $name }».
files-archive-no-space = لا توجد مساحة حرة كافية لاستخراج الأرشيف.
files-archive-empty = لا يوجد في الأرشيف ما يُستخرج.
files-compress-title = ضغط
files-compress-name = اسم الأرشيف
files-compress-format = التنسيق
files-compress-submit = ضغط
files-extract-to-title = استخراج إلى
files-extract-submit = استخراج
files-extract-archives = { $count ->
    [one] أرشيف واحد
    [two] أرشيفان
    [few] { $count } أرشيفات
    [many] { $count } أرشيفًا
   *[other] { $count } أرشيف
}
files-extract-folder-invalid = أدخل مجلدًا للاستخراج إليه.
files-rename-batch-title = { $count ->
    [one] إعادة تسمية عنصر واحد
    [two] إعادة تسمية عنصرين
    [few] إعادة تسمية { $count } عناصر
    [many] إعادة تسمية { $count } عنصرًا
   *[other] إعادة تسمية { $count } عنصر
}
files-rename-batch-mode-replace = استبدال نص
files-rename-batch-mode-add = إضافة نص
files-rename-batch-mode-number = ترقيم
files-rename-batch-find = بحث عن
files-rename-batch-replace-with = استبدال بـ
files-rename-batch-prefix = قبل الاسم
files-rename-batch-suffix = بعد الاسم
files-rename-batch-base = الاسم
files-rename-batch-start = البدء من
files-rename-batch-start-invalid = أدخل عددًا صحيحًا للبدء منه.
files-rename-batch-hint = تبقى الامتدادات كما هي. تُرقَّم العناصر بالترتيب المعروض.
files-rename-batch-preview = معاينة
files-rename-batch-invalid = اسم غير صالح
files-rename-batch-duplicate = الاسم نفسه لعنصر آخر
files-rename-batch-exists = الاسم مستخدم في هذا المجلد
files-rename-batch-swap = الاسمان متبادلان؛ أعد التسمية على خطوتين
files-rename-batch-summary = { $changes ->
    [zero] لن تُعاد تسمية أي عنصر
    [one] ستُعاد تسمية عنصر واحد
    [two] ستُعاد تسمية عنصرين
    [few] ستُعاد تسمية { $changes } عناصر
    [many] ستُعاد تسمية { $changes } عنصرًا
   *[other] ستُعاد تسمية { $changes } عنصر
}
files-rename-batch-problems = { $problems ->
    [zero] لا أسماء تحتاج إلى تصحيح
    [one] اسم واحد يحتاج إلى تصحيح
    [two] اسمان يحتاجان إلى تصحيح
    [few] { $problems } أسماء تحتاج إلى تصحيح
    [many] { $problems } اسمًا يحتاج إلى تصحيح
   *[other] { $problems } اسم يحتاج إلى تصحيح
}
files-rename-batch-nothing = لم يتغيّر أي اسم بعد
files-rename-batch-more = { $count ->
    [one] وعنصر واحد آخر
    [two] وعنصران آخران
    [few] و{ $count } عناصر أخرى
    [many] و{ $count } عنصرًا آخر
   *[other] و{ $count } عنصر آخر
}
files-job-copy = { $count ->
    [one] نسخ عنصر واحد إلى { $destination }
    [two] نسخ عنصرين إلى { $destination }
    [few] نسخ { $count } عناصر إلى { $destination }
    [many] نسخ { $count } عنصرًا إلى { $destination }
   *[other] نسخ { $count } عنصر إلى { $destination }
}
files-job-move = { $count ->
    [one] نقل عنصر واحد إلى { $destination }
    [two] نقل عنصرين إلى { $destination }
    [few] نقل { $count } عناصر إلى { $destination }
    [many] نقل { $count } عنصرًا إلى { $destination }
   *[other] نقل { $count } عنصر إلى { $destination }
}

## Operation history records (src/history_labels.rs)
## Lower-case phrases that name a recorded operation; $operation is one of them.

files-history-undo = التراجع عن { $operation }
files-history-interrupted = عمل منقطع: { $operation }
files-history-preserved-undo = حُفظ عند التراجع عن { $operation }
files-history-preserved-kept-item = حُفظ بالاحتفاظ بعنصر أثناء التراجع عن { $operation }
files-history-preserved-unavailable-item = حُفظ بعد إنهاء عنصر غير متاح أثناء التراجع عن { $operation }
files-history-preserved-unavailable-saved = حُفظ بعد إنهاء نسخة محفوظة غير متاحة أثناء التراجع عن { $operation }
files-history-operation = عملية
files-history-restore-permissions = استعادة أذونات المجلد
files-history-kept-undo-folder = مجلد عمل محفوظ من تراجع منقطع
files-history-create-folder = إنشاء المجلد { $name }
files-history-rename = إعادة تسمية { $source } إلى { $destination }
files-history-create-file = إنشاء الملف { $name }
files-history-set-access = تغيير أذونات { $name }
files-history-rename-batch = { $count ->
    [one] إعادة تسمية عنصر واحد
    [two] إعادة تسمية عنصرين
    [few] إعادة تسمية { $count } عناصر
    [many] إعادة تسمية { $count } عنصرًا
   *[other] إعادة تسمية { $count } عنصر
}
files-history-copy = النسخ إلى { $destination }
files-history-move = النقل إلى { $destination }
files-history-trash = { $count ->
    [one] نقل عنصر واحد إلى سلة المهملات
    [two] نقل عنصرين إلى سلة المهملات
    [few] نقل { $count } عناصر إلى سلة المهملات
    [many] نقل { $count } عنصرًا إلى سلة المهملات
   *[other] نقل { $count } عنصر إلى سلة المهملات
}
files-history-restore-items = { $count ->
    [one] استعادة عنصر واحد من سلة المهملات
    [two] استعادة عنصرين من سلة المهملات
    [few] استعادة { $count } عناصر من سلة المهملات
    [many] استعادة { $count } عنصرًا من سلة المهملات
   *[other] استعادة { $count } عنصر من سلة المهملات
}
files-history-restore = استعادة { $name }
files-history-recover = استرداد { $name }

## Desktop notifications

files-notifications-unavailable = إشعارات سطح المكتب غير متاحة.
files-notification-timed-out = انتهت مهلة إشعار سطح المكتب.
files-notification-not-sent = تعذّر إرسال إشعار سطح المكتب.
files-notifications-busy = إشعارات سطح المكتب مشغولة أو غير متاحة.
files-app-full-name = ملفات Canopa
files-notification-decision = تحتاج عملية إلى قرار
files-notification-worker-stopped = توقفت خدمة إشعارات سطح المكتب قبل أن ترد.
files-completed-detail = اكتملت.
files-notification-decision-body = { $operation } · افتح «العمليات» للمراجعة.

## File operations window

files-recovery-reader-stopped = توقف قارئ الاسترداد قبل أن يرد.
files-operation-queue-unavailable-short = طابور العمليات غير متاح
files-operation-worker-stopped-acceptance = توقفت معالجة العمليات قبل تأكيد القبول.
files-abandon-not-saved = توقف طابور العمليات قبل حفظ التخلي عن العمل.
files-dismissal-not-saved = توقف طابور العمليات قبل حفظ التجاهل.
files-history-heading = سجل الملفات
files-history-latest = الأحدث
files-history-older = الأقدم
files-history-preparing = جارٍ تحضير عمليات الملفات…
files-history-empty = لا توجد عمليات ملفات بعد
files-history-empty-description = ستظهر هنا التغييرات التي تجريها على الملفات في تطبيق الملفات.
files-history-moved-to-trash = نُقل إلى سلة المهملات
files-history-renamed = أُعيدت التسمية
files-history-created-folder = أُنشئ مجلد
files-history-created-document = أُنشئ مستند
files-details = التفاصيل
files-retry-save = إعادة محاولة الحفظ
files-retry-failed-items = إعادة محاولة العناصر الفاشلة
files-continue-remaining = متابعة العمل المتبقي
files-abandon-unfinished = التخلي عن العمل غير المكتمل
files-dismiss-request = تجاهل الطلب
files-dismiss-request-description = يحرّر «تجاهل» هذا الطلب المحفوظ. يبقى العمل المكتمل والتراجع عنه متاحين.
files-retry-failed-recovery = إعادة محاولة نسخ الاسترداد الفاشلة
files-continue-recovery = متابعة نسخة الاسترداد
files-phase-completed = اكتملت
files-phase-queued = في الطابور
files-phase-running = قيد التنفيذ
files-phase-awaiting-review = لم تبدأ · تحتاج إلى مراجعة
files-phase-interrupted = انقطعت · تحتاج إلى مراجعة
files-phase-failed = تعذّر إنهاؤها
files-phase-stopped = توقفت · تحتاج إلى مراجعة
files-phase-start-save-failed = لم تبدأ · تعذّر الحفظ
files-phase-save-failed = لم تُحفظ النتيجة
files-operation-summary = { $status } · { $operation }
files-operation-announcement = { $operation }: { $status }
files-operation-announcement-error = { $operation }: { $status }. { $error }
files-history-renamed-to = أُعيدت التسمية إلى { $name }
files-history-previously = الاسم السابق { $name }
files-history-accepted = قُبل الطلب { $date }
files-history-count = { $count ->
    [zero] لا عمليات
    [one] عملية واحدة
    [two] عمليتان
    [few] { $count } عمليات
    [many] { $count } عملية
   *[other] { $count } عملية
}
files-history-count-latest-first = { $count ->
    [zero] لا عمليات  ·  الأحدث أولًا
    [one] عملية واحدة  ·  الأحدث أولًا
    [two] عمليتان  ·  الأحدث أولًا
    [few] { $count } عمليات  ·  الأحدث أولًا
    [many] { $count } عملية  ·  الأحدث أولًا
   *[other] { $count } عملية  ·  الأحدث أولًا
}

## Transfer details and progress

files-details-completed = الوجهات المكتملة ({ $count })
files-details-failed = العناصر الفاشلة ({ $count })
files-details-skipped = العناصر المتخطاة ({ $count })
files-details-remaining = العناصر المتبقية ({ $count })
files-details-sources = المجلدات المصدر المطلوب مراجعتها ({ $count })
files-details-completed-short = المكتملة ({ $count })
files-details-failed-short = الفاشلة ({ $count })
files-details-skipped-short = المتخطاة ({ $count })
files-details-remaining-short = المتبقية ({ $count })
files-details-sources-short = المصادر ({ $count })
files-details-failure = المصدر
    { $source }
    الوجهة
    { $destination }
    { $error }
files-details-truncated = … (مقتطع)
files-details-failed-to-open = تعذّر فتح تفاصيل النقل. جرّب «التفاصيل» مرة أخرى في «العمليات».
files-review-decision = مراجعة القرار
files-details-section-empty = لا توجد عناصر في هذا القسم.
files-details-entry = { $number }. { $entry }
files-details-page = العناصر من { $first } إلى { $last } من أصل { $count }
files-details-gone = لم تعد هذه العملية متاحة.
files-previous = السابق
files-next = التالي
files-progress-paused-at = توقف مؤقت عند { $name }
files-progress-checking = جارٍ فحص { $name }
files-progress-transferring = جارٍ نقل { $name }
files-progress-counts = العناصر: { $done } من { $total } · { $bytes } من { $total_bytes }
files-progress-counting = العناصر: { $done } من { $total } على الأقل · { $bytes } · جارٍ العدّ…
files-progress-running-counts = { $done ->
    [zero] لا عناصر · { $bytes }
    [one] عنصر واحد · { $bytes }
    [two] عنصران · { $bytes }
    [few] { $done } عناصر · { $bytes }
    [many] { $done } عنصرًا · { $bytes }
   *[other] { $done } عنصر · { $bytes }
}
files-progress-rate = { $size }/ث
files-progress-time-left = بقي نحو { $duration }
files-progress-few-seconds-left = بقيت بضع ثوانٍ
files-progress-rate-and-time = { $rate } · { $left }

## Operations window and custom commands

files-phase-waiting-for-device = في انتظار إزالة الجهاز…
files-output-stdout = الخرج القياسي
files-output-stderr = الخطأ القياسي
files-output-empty = (فارغ)
files-output-truncated = { "[" }اقتُطع الخرج]
files-actions-runtime-unavailable = خدمة الإجراءات المخصصة غير متاحة.
files-actions-runtime-stopped-admission = توقفت خدمة الإجراءات المخصصة قبل أن ترد على طلب القبول.
files-new-browser = متصفح جديد
files-operations-subtitle = تغييرات الملفات وعمليات النقل ونتائج الأوامر
files-custom-commands = الأوامر المخصصة
files-latest-commands = أحدث الأوامر
files-older-commands = الأوامر الأقدم
files-hide-output = إخفاء الخرج
files-show-output = إظهار الخرج
files-previous-page = الصفحة السابقة
files-next-page = الصفحة التالية
files-copy-all-output = نسخ كل الخرج

## Custom action commands

files-action-folder-changed = تغيّر المجلد الأصلي للإجراء. ارجع إلى ذلك المجلد وشغّل الإجراء مرة أخرى.
files-action-item-replaced = استُبدل { $name } أو أُزيل بعد تحديده. حدده وشغّل الإجراء مرة أخرى.
files-action-not-saved = تعذّر حفظ هذا الطلب، لذا لم يُنفَّذ: { $error }
files-action-interrupted = انقطع · ربما لم يكتمل
files-action-run-again = تشغيل مرة أخرى
files-action-dismiss = تجاهل
files-action-command-terminated = أُنهي الأمر
files-action-runtime-stopped = توقفت خدمة الإجراءات المخصصة.
files-action-queue-full = طابور الإجراءات المخصصة غير متاح أو ممتلئ. حاول مرة أخرى.
files-action-close-busy = أنهِ الأوامر المقبولة أو ألغها وسلّم إشعارات اكتمالها قبل إيقاف خدمة الإجراءات المخصصة.
files-action-invalid-request = يتطلب الإجراء المخصص مسارات محددة مطلقة وارتباطه بمجلد العمل الأصلي.
files-action-too-many = عدد الأوامر غير المكتملة أو النتائج غير المسلَّمة كبير جدًا. أنهِ العمل أو ألغه واستلم إشعارات اكتماله قبل بدء أمر آخر.
files-action-sequence-exhausted = نفدت الأرقام التسلسلية للإجراءات المخصصة.
files-action-worker-stopped = توقفت معالجة الأوامر على نحو غير متوقع.
files-output-heading = { $stream }:
files-custom-actions-error = الإجراءات المخصصة: { $error }
files-command-job-folder = { $folder }  ·  المحدد: { $count }
files-action-exit-code = فشل · رمز الخروج { $code }
files-action-could-not-run = تعذّر التشغيل: { $error }

## Properties window

files-properties = الخصائص
files-properties-title-reading = الخصائص: جارٍ القراءة…
files-properties-title = { $count ->
    [one] الخصائص: عنصر واحد
    [two] الخصائص: عنصران
    [few] الخصائص: { $count } عناصر
    [many] الخصائص: { $count } عنصرًا
   *[other] الخصائص: { $count } عنصر
}
files-properties-reading = جارٍ قراءة الخصائص…
files-properties-cancelled = أُلغي فحص الخصائص.
files-properties-copy-location = نسخ الموقع
files-properties-copy-locations = نسخ المواقع
files-properties-link-target = هدف الرابط
files-properties-dimensions = الأبعاد
files-command-properties = الخصائص
files-preferences-properties = الخصائص
files-preferences-section-browsing = التصفح
files-preferences-section-layouts = الأعمدة والقوائم
files-preferences-section-previews = المعاينات والتفاصيل
files-properties-display-window = في نافذة
files-properties-display-panel = في لوحة جانبية
files-properties-created = تاريخ الإنشاء
files-properties-opens-with = يُفتح باستخدام
files-properties-change = تغيير…
files-properties-executable = السماح بالتنفيذ كبرنامج
files-properties-rename-hint = اضغط Enter لإعادة التسمية
files-properties-advanced = وضع الأذونات والمعرّفات
files-properties-access-saving = جارٍ تحديث أذونات الوصول…
files-permission-folder-none = لا وصول
files-permission-folder-list = سرد الملفات فقط
files-permission-folder-access = الوصول إلى الملفات
files-permission-folder-change = إنشاء الملفات وحذفها
files-permission-file-none = لا وصول
files-permission-file-read = قراءة فقط
files-permission-file-write = قراءة وكتابة
files-properties-panel-empty = حدد عنصرًا لعرض خصائصه.
files-properties-hide-panel = إخفاء الخصائص
files-properties-pixels = { $width } × { $height } بكسل
files-properties-size-detail = { $size } ({ $exact })
files-properties-access = الوصول
files-properties-owner = المالك
files-properties-group = المجموعة
files-properties-others = الآخرون
files-properties-account = الحساب
files-properties-permission = الإذن
files-properties-access-identity = { $who } · { $identity }
files-properties-mode = الوضع { $mode } · UID { $uid } · GID { $gid }
files-unavailable = غير متاح
files-kind-symlink = رابط رمزي
files-kind-special-file = ملف خاص
files-size-bytes = { $bytes ->
    [zero] { $bytes } بايت
    [one] بايت واحد
    [two] بايتان
    [few] { $bytes } بايتات
    [many] { $bytes } بايتًا
   *[other] { $bytes } بايت
}
files-date-out-of-range = خارج نطاق التواريخ المدعوم
files-permission-none = لا شيء
files-permission-x = تنفيذ
files-permission-w = كتابة
files-permission-wx = كتابة وتنفيذ
files-permission-r = قراءة
files-permission-rx = قراءة وتنفيذ
files-permission-rw = قراءة وكتابة
files-permission-rwx = قراءة وكتابة وتنفيذ

## Trash window and Restore to folder

files-trash-restore = استعادة
files-trash-restore-to = استعادة إلى…
files-trash-copy = نسخ إلى الحافظة
files-trash-empty = إفراغ سلة المهملات…
files-trash-all-locations = كل المواقع
files-trash-main = سلة المهملات الرئيسية
files-trash-original-unknown = الموقع الأصلي غير معروف
files-trash-deleted = تاريخ الحذف { $date }
files-trash-date-unknown = تاريخ الحذف غير معروف
files-trash-item-description = { $location }، { $date }
files-trash-items = عناصر سلة المهملات
files-trash-items-heading = العناصر في سلة المهملات
files-trash-loading = جارٍ تحميل سلة المهملات…
files-trash-original-unavailable = المعلومات الأصلية غير متاحة. انسخ هذا العنصر لاسترداد محتوياته.
files-trash-some-originals-unavailable = بعض هذه العناصر ليس لها موقع أصلي. انسخها لاسترداد محتوياتها.
files-trash-count-select = { $count ->
    [zero] لا عناصر · حدد عنصرًا لعرض خيارات الاستعادة
    [one] عنصر واحد · حدد عنصرًا لعرض خيارات الاستعادة
    [two] عنصران · حدد عنصرًا لعرض خيارات الاستعادة
    [few] { $count } عناصر · حدد عنصرًا لعرض خيارات الاستعادة
    [many] { $count } عنصرًا · حدد عنصرًا لعرض خيارات الاستعادة
   *[other] { $count } عنصر · حدد عنصرًا لعرض خيارات الاستعادة
}
files-select-item-for-restore = حدد عنصرًا لعرض خيارات الاستعادة
files-trash-empty-title = سلة المهملات فارغة
files-trash-empty-description = ستظهر هنا العناصر المنقولة إلى سلة المهملات.
files-trash-subtitle = استعد الملفات المحذوفة إلى موقعها الأصلي أو إلى مجلد آخر، أو احذفها نهائيًا.
files-restore-dialog-failed = تعذّر فتح مربع حوار وجهة الاستعادة.
files-operation-queue-not-ready = طابور العمليات غير جاهز. حاول مرة أخرى.
files-enter-destination-folder = أدخل مجلد وجهة محليًا.
files-folder-path = مسار المجلد
files-location-line = الموقع · { $location }
files-destination-folder = مجلد الوجهة
files-restore-name-taken = إذا كان هذا الاسم مستخدمًا، يبقى العنصر في سلة المهملات.
files-restore-names-taken = يبقى في سلة المهملات أي عنصر يكون اسمه مستخدمًا.
files-restore-here = استعادة هنا

## Recovery window, Recover a copy and the folder chooser

files-recovery-recover = استرداد نسخة…
files-recovery-keep = الاحتفاظ في الاسترداد
files-recovery-load-more = تحميل المزيد
files-recovery-reconcile = تسوية العمل المنقطع
files-recovery-view-operations = عرض العمليات
files-recovery-held = محفوظة للتراجع
files-recovery-held-modified = تاريخ التعديل { $date }  ·  محفوظة للتراجع
files-recovery-saved-copies = النسخ المحفوظة
files-recovery-loading = جارٍ تحميل الاسترداد…
files-recovery-count = { $count ->
    [zero] لا نسخ محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [one] نسخة محفوظة واحدة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [two] نسختان محفوظتان · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [few] { $count } نسخ محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [many] { $count } نسخة محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
   *[other] { $count } نسخة محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
}
files-recovery-count-loaded = { $count ->
    [zero] لم تُحمَّل أي نسخة محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [one] حُمّلت نسخة محفوظة واحدة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [two] حُمّلت نسختان محفوظتان · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [few] حُمّلت { $count } نسخ محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
    [many] حُمّلت { $count } نسخة محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
   *[other] حُمّلت { $count } نسخة محفوظة · ينشئ الاسترداد نسخة ويُبقي النسخة المحفوظة.
}
files-recovery-empty = لا توجد نسخ محفوظة
files-recovery-empty-description = تظهر هنا النسخ المحفوظة عند استبدال الملفات. تعرض «العمليات» أحدث تغييرات ملفاتك.
files-recovery-subtitle-interrupted = النسخ المحفوظة والعمليات المنقطعة
files-recovery-subtitle = استرداد نسخة من إصدار سابق.
files-recovery-saved-versions = النسخ المحفوظة
files-recovery-select = حدد نسخة لاختيار مكان استردادها
files-recovery-interrupted-notice = { $operation }: { $message }
files-recovery-destination-invalid = أدخل مجلد وجهة محليًا واسم ملف صالحًا.
files-recovery-name-invalid = أدخل اسم ملف أو مسارًا محليًا كاملًا أو عنوان URI لملف.
files-recovery-no-copy = لم تُنشأ أي نسخة. راجع الوجهة وحاول مرة أخرى.
files-recovery-dialog-failed = تعذّر فتح مربع حوار وجهة الاسترداد.
files-recovery-keep-name = الاحتفاظ باسم الملف المحفوظ
files-file-name = اسم الملف
files-recovery-new-name = اسم ملف جديد (اختياري)
files-recovery-submitting = جارٍ إرسال طلب نسخة الاسترداد…
files-recovery-in-progress = طلب النسخ قيد التنفيذ. يستمر العمل المقبول بعد إغلاق هذه النافذة.
files-recovery-hint = الرمز ~ هو مجلدك الرئيسي. اترك اسم الملف فارغًا للاحتفاظ بالاسم المحفوظ.
files-recovery-recover-here = استرداد هنا
files-destination-up = أعلى
files-destination-no-subfolders = لا توجد مجلدات فرعية
files-destination-reading = جارٍ قراءة المجلدات…
files-destination-use = استخدام هذا المجلد
files-browse = تصفح…

## Open With and launch confirmation ($name is a file name)

files-open-could-not-open = تعذّر فتح «{ $name }»: { $error }
files-open-default-failed = تعذّر جعل { $application } التطبيق الافتراضي: { $error }
files-open-start-failed = تعذّر تشغيل { $name }: { $error }
files-open-start-file-failed = تعذّر تشغيل «{ $name }»: { $error }
files-open-link-failed = تعذّر فتح الرابط: { $error }
files-open-run-failed = تعذّر تنفيذ «{ $name }»: { $error }
files-open-terminal-missing = يحتاج التشغيل في طرفية إلى xdg-terminal-exec؛ ثبّته لاختيار الطرفية التي تريدها.
files-open-failed = فشل فتح الملف: { $error }
files-open-with-title = فتح باستخدام
files-open-run-script-title = هل تريد تشغيل هذا السكربت؟
files-open-run-program-title = هل تريد تشغيل هذا البرنامج؟
files-open-untrusted-title = مشغّل تطبيق غير موثوق
files-open-choose-one = اختر تطبيقًا لفتح «{ $name }».
files-open-choose-many = اختر تطبيقًا لفتح الملفات (العدد: { $count }).
files-open-script-message = «{ $name }» سكربت قابل للتنفيذ. لا تشغّله إلا إذا كنت تثق بمصدره.
files-open-program-message = «{ $name }» برنامج قابل للتنفيذ. لا تشغّله إلا إذا كنت تثق بمصدره.
files-open-untrusted-message = التطبيق «{ $application }» ({ $file }) غير مثبّت في مجلد للتطبيقات وغير معلَّم كملف قابل للتنفيذ. لا تشغّله إلا إذا كنت تثق بمصدره. إذا جعلت الملف قابلًا للتنفيذ فسيثق به تطبيق الملفات.
files-open-file-failed = تعذّر فتح الملف.
files-open-list-failed = تعذّر سرد التطبيقات.
files-open-interrupted = انقطع التشغيل.
files-open-dialog-failed = تعذّر فتح مربع الحوار.
files-open-search = البحث في التطبيقات
files-open-looking = جارٍ البحث عن تطبيقات…
files-open-no-match = لا توجد تطبيقات مطابقة
files-open-recommended = موصى بها
files-open-other = تطبيقات أخرى
files-open-applications = التطبيقات
files-open-set-default = تعيين كافتراضي للنوع { $mime }
files-open-in = فتح في { $application }
files-open-run-in-terminal = تشغيل في الطرفية
files-open-run = تشغيل
files-open-as-text = فتح كنص
files-open-launch = تشغيل

## Device and server questions (passwords, choices)

files-device-q-connect = الاتصال بخادم
files-device-q-unlock = فتح قفل الجهاز
files-device-q-busy = الجهاز مشغول
files-device-q-host-identity = التحقق من هوية الخادم
files-device-q-server = سؤال من الخادم
files-device-q-device = سؤال من الجهاز
files-device-q-failed = تعذّر فتح سؤال الجهاز. راجعه في «العمليات» للمحاولة مرة أخرى.
files-device-q-too-long = يتجاوز الحقل الحد الأقصى للإدخال.
files-device-q-pim-invalid = أدخل عددًا صحيحًا في حقل PIM.
files-device-q-username = اسم المستخدم
files-device-q-domain = النطاق
files-device-q-password = كلمة المرور
files-device-q-pim = PIM (اختياري)
files-device-q-anonymous = الاتصال كمجهول
files-device-q-hidden = وحدة تخزين مخفية
files-device-q-system = وحدة تخزين النظام
files-device-q-remembered = يحفظ نظام GVFS كلمة المرور في سلسلة مفاتيحك، وليس تطبيق الملفات.
files-device-q-this-request = يستخدم تطبيق الملفات بيانات الدخول هذه لهذا الطلب فقط.
files-device-q-unlock-button = فتح القفل
files-device-q-close-app = أغلق التطبيق قبل إعادة المحاولة.
files-device-q-host-explanation = لا تتابع إلا إذا كنت تتوقع الاتصال بهذا الخادم، على شبكتك مثلًا. يتذكر SSH هويته للمرة القادمة؛ وإذا تغيّرت لاحقًا فلن يتمكن تطبيق الملفات من الاتصال حتى يُتحقق منها.
files-remember-never = نسيان كلمة المرور فورًا
files-remember-session = تذكّرها حتى تسجيل الخروج
files-remember-keyring = تذكّرها في سلسلة المفاتيح

## Network: sidebar section and Connect to Server

files-network = الشبكة
files-network-title = الاتصال بخادم
files-network-bookmarks-failed = تعذّر تحديث إشارات GTK المرجعية: { $error }
files-network-wait-for-folder = انتظر حتى يُحمَّل المجلد ثم اتصل مرة أخرى.
files-network-unavailable = مواقع الشبكة غير متاحة.
files-network-dialog-failed = تعذّر فتح نافذة الاتصال بخادم.
files-network-window-closed = أُغلقت نافذة تطبيق الملفات الخاصة به.
files-network-open-failed = تعذّر فتح الملف: { $error }
files-network-location = موقع شبكة
files-network-phone = هاتف
files-network-camera = كاميرا
files-network-disconnect = قطع الاتصال مع { $device }
files-network-remove-bookmark = إزالة الإشارة المرجعية { $name }
files-network-other-locations = مواقع أخرى…
files-network-address = عنوان الخادم
files-network-address-hint = smb:// أو sftp:// أو ftp:// أو ftps:// أو dav:// أو davs:// أو nfs://. يطلب تطبيق الملفات كلمة المرور عندما يحتاج إليها الخادم.
files-network-add-bookmark = إضافة إلى الإشارات المرجعية
files-network-bookmarked = الخوادم ذات الإشارات المرجعية
files-network-server = { $name } · { $uri }
files-network-on-this-network = على هذه الشبكة
files-network-looking = جارٍ البحث…
files-network-no-servers = لم يُعثر على خوادم. أدخل عنوانًا أعلاه.
files-network-empty = هذا الموقع فارغ.
files-network-truncated = تُعرض المدخلات الأولى فقط.
files-network-connect = اتصال

## Clipboard, drag and drop, search

files-clipboard-unavailable-retry = حافظة الملفات قيد البدء أو غير متاحة. حاول مرة أخرى.
files-clipboard-storage-not-ready = وحدة التخزين المصدر غير جاهزة. حاول مرة أخرى بعد أن تصبح متاحة.
files-clipboard-identities-exhausted = نفدت معرّفات الحافظة. أعد تشغيل تطبيق الملفات.
files-clipboard-prepare-stopped = توقفت معالجة العمليات قبل تحضير التحديد
files-clipboard-nothing-ready = لا يوجد في الحافظة تحديد ملفات جاهز. انتظر حتى ينتهي النسخ أو القص ثم حاول مرة أخرى.
files-clipboard-selection-gone = لم يعد التحديد المحضَّر متاحًا
files-clipboard-unavailable = حافظة الملفات غير متاحة
files-clipboard-original-gone = التحديد الأصلي غير متاح. انسخ الملفات أو قصها مرة أخرى.
files-drag-worker-stopped = توقفت معالجة تحضير السحب قبل أن ترد
files-drag-changed = تغيّرت قائمة الملفات المسحوبة أو أُلغيت. ابدأ سحبًا جديدًا.
files-drag-origin-unavailable = مصدر السحب الأصلي غير متاح
files-drop-status-gone = لم تعد حالة نقل الملفات المفلتة متاحة. راجع النتيجة في «العمليات».
files-quick-look-unavailable = الملف المطلوب للنظرة السريعة غير متاح
files-search-could-not-start = تعذّر بدء البحث: { $error }
files-drag-read-failed = تعذّرت قراءة الملفات المسحوبة: { $error }
files-clipboard-cut-not-updated = انتهى النقل، لكن تعذّر تحديث تحديد القص الخاص به: { $error }. انسخ الملفات المتبقية أو قصها مرة أخرى.
files-drop-copy = نسخ إلى { $folder }
files-drop-move = نقل إلى { $folder }
files-drop-refused = يتعذّر الإفلات في { $folder }
files-drop-already-there = موجود في { $folder }
files-drop-badge = { $action } · { $items }
files-drop-checking = جارٍ فحص { $folder }

## View options for one folder

files-view-state-worker-stopped = توقفت معالجة حالة العرض قبل الحفظ.
files-pixels = { $pixels } بكسل
files-folder-reverse-order = ترتيب عكسي
files-folder-tree = عرض المجلدات كشجرة
files-folders-first = المجلدات قبل الملفات
files-folder-modified-time = وقت التعديل
files-folder-remembered = تُحفظ الاختيارات لهذا المجلد.

## Custom Actions editor

files-actions-count-invalid = { $action }: يجب أن تكون قيمة «{ $field }» عددًا صحيحًا غير سالب.
files-actions-error = { $action }: { $error }
files-actions-minimum = الحد الأدنى للعناصر
files-actions-maximum = الحد الأقصى للعناصر
files-actions-status-initial = اضبط إجراءً ثم احفظ. Ctrl+S لحفظ كل الإجراءات.
files-actions-saved = تم الحفظ. الإجراءات جاهزة في كل نوافذ تطبيق الملفات.
files-actions-reloaded = أُعيد التحميل. إجراءاتك المحفوظة جاهزة.
files-actions-new-name = إجراء جديد
files-actions-recording = اضغط اختصارًا. Escape للإلغاء، وBackspace للمسح.
files-actions-shortcut-modifier = استخدم Ctrl أو Alt أو Super أو مفتاح وظيفة لاختصار الإجراء.
files-actions-subtitle = أوامر للملفات والمجلدات
files-actions-changed-outside = تغيّرت الإعدادات خارج هذا المحرر. احتُفظ بمسودتك؛ اختر «إعادة التحميل» لاستخدام الإعدادات المحفوظة.
files-actions-add = إضافة إجراء
files-actions-delete = حذف
files-actions-discard-question = هل تريد تجاهل تغييرات الإجراءات غير المحفوظة؟
files-actions-reload-question = هل تريد إعادة التحميل وتجاهل تغييرات الإجراءات غير المحفوظة؟
files-actions-details = تفاصيل الإجراء
files-actions-name-example = تغيير حجم الصور
files-actions-icon = الأيقونة (اختياري)
files-actions-command = الأمر
files-actions-command-hint = %f المسار الأول · %F كل المسارات · %n الاسم الأول · %N كل الأسماء
    %d المجلد الحالي · %% علامة النسبة المئوية
    ضع الوسائط التي تحتوي على مسافات بين علامتي اقتباس. استدعِ الصدفة صراحةً عندما يحتاج إليها الأمر.
files-actions-availability = التوفر
files-actions-patterns = أنماط أسماء الملفات
files-actions-patterns-hint = افصل بين الأنماط بفاصلة منقوطة لاتينية «;».
files-actions-files = الملفات
files-actions-folders = المجلدات
files-actions-count-hint = الحد الأدنى 0 يسمح بعدم تحديد أي عنصر. الحد الأقصى 0 يسمح بأي عدد من العناصر.
files-actions-ways-to-run = طرق التشغيل
files-actions-shortcut = الاختصار (اختياري)
files-actions-record = تسجيل اختصار…
files-actions-toolbar = إظهار في شريط الأدوات
files-actions-undo-note = تعمل الأوامر المخصصة خارج سجل التراجع في تطبيق الملفات.
files-actions-empty = لا توجد إجراءات مخصصة بعد
files-actions-empty-description = أضف أمرًا إلى قائمة السياق أو عيّن اختصار لوحة مفاتيح.
files-actions-save = حفظ الإجراءات

## Quick Look and media playback

files-preview-window-failed-browser = تعذّر فتح معاينة عائمة لهذا المتصفح
files-preview-window-failed-trash = تعذّر فتح معاينة عائمة لسلة المهملات
files-preview-window-failed-recovery = تعذّر فتح معاينة عائمة للاسترداد
files-preview-stopped = توقف تحضير المعاينة
files-preview-title = نظرة سريعة: { $name }
files-preview-close = إغلاق المعاينة
files-preview-zoom-out = تصغير
files-preview-fit = ملاءمة النافذة
files-preview-actual-size = الحجم الفعلي
files-preview-zoom-in = تكبير
files-preview-fit-short = ملاءمة
files-preview-actual-short = 1:1
files-preview-open-with = فتح باستخدام { $app }
files-preview-previous-item = العنصر السابق (سهم لأعلى)
files-preview-next-item = العنصر التالي (سهم لأسفل)
files-preview-position = { $index } من { $count }
files-preview-page = { $page } / { $pages }
files-preview-preparing = جارٍ تحضير المعاينة…
files-preview-unavailable = المعاينة غير متاحة: { $error }
files-preview-folder = { $count ->
    [zero] مجلد · لا عناصر
    [one] مجلد · عنصر واحد
    [two] مجلد · عنصران
    [few] مجلد · { $count } عناصر
    [many] مجلد · { $count } عنصرًا
   *[other] مجلد · { $count } عنصر
}
files-preview-media-unavailable = معاينة الوسائط غير متاحة. افتح الملف في تطبيقك المعتاد.
files-preview-none = لا تتوفر معاينة. افتح الملف في التطبيق المعتاد.
files-preview-select = حدد ملفًا لمعاينته
files-preview-text-truncated = النص مقتطع
files-preview-preparing-short = جارٍ التحضير…
files-preview-text = معاينة نص
files-preview-image = معاينة صورة
files-preview-pdf = معاينة PDF
files-preview-audio = معاينة صوت
files-preview-audio-short = صوت
files-preview-video = معاينة فيديو
files-preview-video-short = فيديو
files-media-preparing = جارٍ تحضير الوسائط…
files-media-stopped = توقفت معاينة الوسائط.
files-media-preparing-frame = جارٍ تحضير إطار الفيديو…
files-media-playing = جارٍ تشغيل الصوت
files-media-ended = انتهى التشغيل
files-media-paused = التشغيل متوقف مؤقتًا
files-media-ready = جاهز للتشغيل
files-media-play = تشغيل
files-media-pause = إيقاف مؤقت
files-media-mute = كتم
files-media-unmute = إلغاء الكتم
files-media-time = { $elapsed } / { $total }
files-media-time-seeking = { $elapsed } / { $total } · جارٍ الانتقال…
files-media-seek = الانتقال إلى موضع
files-media-seek-unavailable = الانتقال غير متاح
files-media-volume = مستوى الصوت { $volume }

## Recovery items (why a version is kept)

files-recovery-kept-interrupted = احتفظت بها عملية منقطعة. استرداد نسخة يترك النسخة المحفوظة كما هي.
files-recovery-newer-work = تحتوي هذه النسخة المحفوظة على عمل أحدث أو غير متوقع. وهي محمية من التنظيف التلقائي.
files-recovery-protected = هذه النسخة محمية من التنظيف التلقائي. استرداد نسخة يتركها كما هي.
files-recovery-needed-by-undo = ما زال التراجع عن عملية يحتاج إليها. استرداد نسخة يُبقيها متاحة للتراجع.
files-recovery-undo-expired = بقيت بعد انتهاء صلاحية التراجع المرتبط بها. استرداد نسخة يترك النسخة المحفوظة كما هي.
files-recovery-saved-return = إرجاع منقطع لوجهة محفوظة. يحفظ «الاحتفاظ في الاسترداد» مجلد العمل الأصلي ولا يثبّت إلا الإرجاع الوارد المكتمل.
files-recovery-saved-returned = أُرجعت الوجهة المحفوظة من قبل. يحفظ «الاحتفاظ في الاسترداد» مجلد العمل هذا وينهي التراجع المسجل دون تكرار الإرجاع.
files-recovery-copy-undo = مجلد عمل لتراجع منقطع عن نسخ. يحفظ «الاحتفاظ في الاسترداد» محتوياته ويُبقي سجل التراجع الأصلي متاحًا.
files-recovery-undo-cleanup = مجلد عمل لتراجع مكتمل. يحفظ «الاحتفاظ في الاسترداد» محتوياته دون تكرار خطوة التراجع المكتملة.
files-recovery-undo-return = إرجاع منقطع أثناء التراجع. يحفظ «الاحتفاظ في الاسترداد» مجلد العمل هذا بأكمله ويترك سجل التراجع الأصلي دون تغيير.
files-recovery-undo-recovery = استرداد منقطع أثناء التراجع. يحفظ «الاحتفاظ في الاسترداد» كل مجلدات العمل ويُبقي سجل التراجع الأصلي متاحًا.
files-recovery-work-folder = يضم كل الملفات في مجلد العمل هذا. يحفظ «الاحتفاظ في الاسترداد» كل مجلدات العمل ويتيح لك متابعة النقل الأصلي.
files-recovery-interrupted-file = ملف منقطع. يحفظ «الاحتفاظ في الاسترداد» كل مجلدات العمل ويتيح لك متابعة النقل الأصلي.
files-recovery-copy-cancelled = أُلغيت نسخة الاسترداد قبل بدء عمل آخر.
files-recovery-copy-attention = تحتاج نسخة الاسترداد إلى انتباهك
files-recovery-identities-exhausted = نفدت معرّفات فهرس الاسترداد. أغلق نافذة الاسترداد وافتحها من جديد.
files-recovery-reader-stopped-reopen = توقف قارئ الاسترداد. أغلق نافذة الاسترداد وافتحها من جديد.
files-recovery-read-cancelled = أُلغيت قراءة الاسترداد
files-recovery-queue-stopped = توقف طابور العمليات أثناء قراءة الاسترداد.
files-recovery-refresh-unavailable = التحديث التلقائي غير متاح للمسار { $path }: { $error }. استخدم «تحديث».

## Device helper results

files-device-request-unsupported = طلب الجهاز غير مدعوم أو قيد الإيقاف.
files-device-not-local = لم يعد الجهاز متاحًا كمجلد محلي.
files-device-outside-mount = الموقع الموصول خارج نقطة وصله.
files-transfer-partial-kept = احتُفظ بالبيانات المنسوخة جزئيًا في الاسترداد.
files-device-helper-stopped = توقفت الأداة المساعدة للأجهزة قبل تأكيد هذا الطلب. ربما تغيّر الجهاز. { $message }
files-transfer-destination-changed = مجلد الوجهة غير متاح أو تغيّر: { $error }
files-transfer-source-retained = احتُفظ بالمصدر، وبقيت وجهته المتغيّرة أيضًا: { $error }
files-undo-trash-info-unverified = يتعذّر التحقق من معلومات سلة المهملات: { $error }
files-jobs-completed-before-interruption = اكتملت عملية نظام الملفات رقم { $operation } قبل الانقطاع؛ استُعيدت نتيجتها المسجلة.
files-jobs-result-restored = { $detail } · استُعيدت النتيجة المسجلة لنظام الملفات بعد الانقطاع

## Device requests: refusals and errors

files-device-already-settled = انتهى طلب الجهاز هذا من قبل.
files-device-no-more-answers = لم يعد طلب الجهاز هذا يقبل إجابات.
files-device-observation-changed = تغيّرت حالة الجهاز المرصودة. حدّث وحاول مرة أخرى.
files-device-gone = لم يعد الجهاز متاحًا.
files-device-unsupported-operation = لم يعد الجهاز يدعم هذه العملية.
files-device-request-id-used = استُخدم معرّف طلب الجهاز هذا من قبل.
files-device-another-request = ما زال طلب جهاز آخر قيد التنفيذ.
files-device-address-invalid = عنوان الخادم غير صالح.
files-device-cannot-list = يتعذّر سرد محتويات هذا الموقع.
files-device-still-listing = ما زال تطبيق الملفات يسرد مواقع أخرى. حاول مرة أخرى بعد قليل.
files-device-listing-timeout = استغرق سرد محتويات هذا الموقع وقتًا طويلًا.
files-device-capability-gone = لم تعد إمكانية الجهاز هذه متاحة.
files-device-question-changed = تغيّر سؤال الجهاز هذا.
files-device-invalid-credentials = بيانات الدخول إلى الجهاز غير صالحة.
files-device-answer-mismatch = لا تطابق الإجابة سؤال الجهاز الحالي.
files-device-runtime-stopping = خدمة الأجهزة قيد الإيقاف.
files-device-question-changed-or-cancelled = تغيّر سؤال الجهاز هذا أو أُلغي.
files-device-prepare-failed = تعذّر تحضير طلب الجهاز.
files-device-request-too-large = يتجاوز طلب الجهاز الحد الأقصى للحجم.
files-device-helper-unavailable = الأداة المساعدة للأجهزة غير متاحة.
files-device-helper-full = يتعذّر على الأداة المساعدة للأجهزة قبول طلبات أخرى.
files-device-notifications-pending = ما زالت إشعارات الأجهزة معلّقة. انتظر وصولها قبل بدء عمل آخر على الأجهزة.
files-device-removal-in-progress = ما زالت إزالة جهاز قيد التنفيذ.
files-device-observation-changed-refresh = تغيّرت حالة هذا الجهاز المرصودة. حدّث وحاول مرة أخرى.
files-device-cannot-remove = تتعذّر إزالة هذا الجهاز حاليًا.
files-device-cannot-mount = يتعذّر وصل هذا الجهاز حاليًا.
files-device-helper-stopped-short = توقفت الأداة المساعدة للأجهزة.
files-device-work-active = ما زال العمل على الأجهزة جاريًا أو قيد الإيقاف.
files-device-location-stale = لم يعد موقع الجهاز هذا حاليًا. حدد الجهاز مرة أخرى لفتحه.

## Device notifications

files-device-notification-decision = يحتاج الجهاز إلى قرار
files-device-notification-mounted = تم وصل الجهاز.
files-device-notification-remote = تم الاتصال، لكن GVFS لا يوفّر مجلدًا محليًا له.
files-device-notification-powered-off = أُوقف تشغيل الجهاز.
files-device-notification-ejected = أُخرج الجهاز.
files-device-notification-unmounted = تم فصل الجهاز.

## Operation and clipboard refusals

files-jobs-attention-full = طابور العمليات التي تحتاج إلى انتباهك ممتلئ. راجع العمل المعلّق قبل إرسال المزيد.
files-clipboard-other-runtime = ينتمي تحديد الحافظة السابق إلى جلسة تشغيل أخرى. انسخ تحديدًا جديدًا أو قصه.
files-clipboard-other-history = ينتمي هذا التحديد إلى سجل عمليات آخر أو جلسة تشغيل أخرى. حدد الملفات مرة أخرى.
files-clipboard-cut-pasting = يجري لصق هذا القص بالفعل. انتظر نتيجته قبل اللصق مرة أخرى.
files-clipboard-cut-finished = انتهى هذا القص. انسخ تحديدًا جديدًا أو قصه.
files-clipboard-cut-pasting-continue = يجري لصق هذا القص بالفعل. انتظر نتيجته قبل المتابعة.
files-dismissal-not-ready = هذا الطلب غير جاهز للتجاهل. أنهِ العمل الجاري أو ألغه واحفظ نتيجته أولًا.
files-dismissal-unavailable = الطلب غير متاح.
files-dismissal-stopped-only = لا يمكن تجاهل طلب إلا إذا كان طلبًا عاديًا متوقفًا.
files-dismissal-done = جرى تجاهل الطلب بعد المراجعة. العمل المكتمل والتراجع عنه محفوظان.
files-drop-destination-changed = تغيّرت وجهة الإفلات. راجع المجلد وابدأ سحبًا جديدًا.
files-drag-ended = انتهى هذا السحب من قبل. ابدأ سحبًا جديدًا.
files-drag-too-many-folders = فحص هذا السحب عددًا كبيرًا جدًا من المجلدات. ابدأ سحبًا جديدًا.
files-drop-binding-invalid = يتطلب الإفلات وجهة مطلقة وارتباطًا بالمجلد الأصلي.
files-drop-outside-folder = هدف الإفلات خارج مجلد المتصفح الأصلي.
files-drop-same-folder = العناصر موجودة في هذا المجلد من قبل.
files-drag-cancelled = أُلغي تحضير السحب.
files-recovery-not-ready = نسخة الاسترداد هذه غير جاهزة للمتابعة.
files-recovery-request-gone = لم يعد طلب الاسترداد متاحًا.
files-recovery-no-plan = لم تبقَ خطة استرداد دقيقة لهذا العنصر. حدّث الاسترداد لاختيار نسخة جديدة.
files-recovery-handed-off = سُلّمت متابعة الاسترداد هذه من قبل أو لم تعد متاحة.
files-original-destination-gone = بيانات الوجهة الأصلية المرصودة غير متاحة.
files-original-source-gone = بيانات المصدر الأصلي المرصودة غير متاحة.
files-recovery-not-recovery = النتيجة المتوقفة ليست نسخة استرداد.
files-rename-needs-entry = تحتاج إعادة التسمية إلى عنصر محدد ومجلد بمسار مطلق.
files-rename-other-runtime = تنتمي إعادة التسمية هذه إلى جلسة تشغيل أخرى. حدد العنصر مرة أخرى.
files-rename-accepted = قُبلت إعادة التسمية هذه من قبل. حدد العنصر مرة أخرى.
files-transfer-not-ready = هذا النقل غير جاهز للمتابعة.
files-transfer-no-plan = لا توجد خطة نقل فعلية دقيقة لهذا الطلب. تحتاج النتائج المحفوظة إلى مراجعة قبل بدء عمل جديد.
files-transfer-handed-off = سُلّم هذا الجزء من النقل من قبل أو لم يعد متاحًا.
files-original-destination-placement-gone = موضع الوجهة الأصلي غير متاح.
files-original-source-placement-gone = موضع المصدر الأصلي غير متاح.
files-transfer-not-transfer = النتيجة المتوقفة ليست عملية نقل.

## Restore from Trash results

files-restore-needs-finalization = سُجّلت الاستعادة؛ يحتاج إتمام السجل إلى مراجعة.
files-restore-needs-review = تحتاج الاستعادة إلى مراجعة قبل إجراء تغييرات أخرى.
files-restore-cancelled = أُلغيت الاستعادة قبل نقل العنصر.
files-restore-not-restored = لم يُستعد العنصر المخزّن.
files-restore-done = استُعيد العنصر.

## Storage checks

files-storage-not-prepared = لم تُحضَّر حماية التخزين. انتظر حتى يكتمل بدء تطبيق الملفات، أو أعد تشغيله إذا فشلت مراقبة التخزين.
files-storage-cancelled = أُلغي فحص التخزين.
files-storage-location-changed = تغيّر موقع التصفح بعد الطلب. تحقق من الموقع المقصود وأعد المحاولة.
files-storage-not-returned = لم تعد وحدة التخزين الأصلية لهذا الطلب إلى الاتصال. أعد توصيل الجهاز المقصود قبل إعادة المحاولة، أو ابدأ عملية جديدة بعد مراجعة المواقع.
files-storage-device-changed = تغيّر الجهاز في هذا الموقع بعد الطلب. تحقق من الجهاز المقصود وأعد المحاولة.
files-storage-changed = تغيّرت وحدة التخزين أثناء تحضير الطلب. أعد محاولة العملية.
files-storage-device-unavailable = جهاز هذا الموقع غير متاح. أعد توصيل الجهاز المقصود ثم أعد محاولة العملية.
files-device-remove-named = إزالة { $device }
files-device-connect-named = الاتصال مع { $device }
files-device-notification-connected = تم الاتصال.
files-device-notification-cancelled = أُلغي.

## Network locations: missing backends and connection failures

files-network-missing-gvfs = يتعذّر على تطبيق الملفات { $kind ->
    [smb] فتح مشاركات Windows (SMB)
    [sftp] فتح خوادم SSH (SFTP)
    [ftp] فتح خوادم FTP
    [dav] فتح خوادم WebDAV
    [nfs] فتح خوادم NFS
    [mtp] فتح الهواتف ومشغّلات الوسائط (MTP)
    [ptp] فتح الكاميرات (PTP)
    [afc] فتح أجهزة iPhone وiPad
    [network] تصفح الشبكة المحلية
   *[other] فتح هذا النوع من المواقع
}: نظام GVFS غير مثبّت أو تنقصه الواجهة الخلفية { $scheme }. ثبّت الحزمة gvfs.
files-network-missing-package = يتعذّر على تطبيق الملفات { $kind ->
    [smb] فتح مشاركات Windows (SMB)
    [sftp] فتح خوادم SSH (SFTP)
    [ftp] فتح خوادم FTP
    [dav] فتح خوادم WebDAV
    [nfs] فتح خوادم NFS
    [mtp] فتح الهواتف ومشغّلات الوسائط (MTP)
    [ptp] فتح الكاميرات (PTP)
    [afc] فتح أجهزة iPhone وiPad
    [network] تصفح الشبكة المحلية
   *[other] فتح هذا النوع من المواقع
}: ثبّت الحزمة { $package } ثم حاول مرة أخرى.
files-network-missing-backend = يتعذّر على تطبيق الملفات { $kind ->
    [smb] فتح مشاركات Windows (SMB)
    [sftp] فتح خوادم SSH (SFTP)
    [ftp] فتح خوادم FTP
    [dav] فتح خوادم WebDAV
    [nfs] فتح خوادم NFS
    [mtp] فتح الهواتف ومشغّلات الوسائط (MTP)
    [ptp] فتح الكاميرات (PTP)
    [afc] فتح أجهزة iPhone وiPad
    [network] تصفح الشبكة المحلية
   *[other] فتح هذا النوع من المواقع
}: لا توجد في GVFS واجهة خلفية تدعم ذلك.
files-network-unreachable = يتعذّر على تطبيق الملفات الوصول إلى { $server }. تأكد من أن الخادم مشغّل ومتصل بالشبكة ومن صحة العنوان ({ $detail }).
files-network-login-refused = رفض { $server } تسجيل الدخول. تحقق من اسم المستخدم والنطاق وكلمة المرور ({ $detail }).
files-network-connect-failed = تعذّر على تطبيق الملفات الاتصال مع { $server }.
files-network-connect-failed-detail = تعذّر على تطبيق الملفات الاتصال مع { $server }: { $detail }.

## Operation results that need review

files-drop-destination-unavailable = وجهة الإفلات تغيّرت أو غير متاحة: { $error }
files-jobs-completion-unverified = تعذّر التحقق من الاكتمال المسجل؛ راجع العمل المنقطع: { $error }
files-jobs-completion-not-saved = لم تُحفظ نتيجة الاكتمال المسجلة: { $error }
files-jobs-transfer-unverified = تعذّر التحقق من النقل الذي جرت مراجعته: { $reason }
files-jobs-recorded-transfer-unverified = تعذّر التحقق من النقل المسجل؛ راجع العمل المنقطع: { $error }
files-jobs-transfer-end-not-saved = لم تُحفظ نهاية النقل: { $error }
files-jobs-transfer-result-not-saved = لم تُحفظ نتيجة النقل المسجلة: { $error }
files-jobs-transfer-receipt-not-saved = اكتمل العمل على الملفات، لكن لم يُحفظ إيصال اكتمال النقل: { $error }
files-jobs-receipt-not-saved = اكتمل العمل على الملفات، لكن لم يُحفظ إيصال اكتماله: { $error }

## File clipboard

files-clipboard-changed = تغيّرت الحافظة أثناء قراءتها. الصق مرة أخرى.
files-clipboard-busy = الحافظة مشغولة. حاول مرة أخرى.
files-clipboard-busy-paste = الحافظة مشغولة. انتظر حتى ينتهي النسخ أو القص ثم الصق مرة أخرى.
files-clipboard-owner-silent = لم يستجب التطبيق صاحب محتوى الحافظة. انسخ الملفات مرة أخرى.
files-clipboard-not-accepted-compositor = لم يقبل مدير النوافذ تحديد الملفات. انسخ الملفات مرة أخرى.
files-clipboard-compositor-silent = لم يستجب مدير النوافذ أثناء بدء حافظة الملفات
files-clipboard-starting = حافظة الملفات قيد البدء. حاول مرة أخرى.
files-clipboard-disconnected = انقطع الاتصال بحافظة ملفات Wayland
files-clipboard-replaced = استُبدل محتوى الحافظة قبل انتهاء النسخ أو القص
files-clipboard-unsupported = لا يدعم مدير النوافذ أي بروتوكول للتحكم في بيانات الحافظة (ext-data-control-v1 أو wlr-data-control)
files-clipboard-no-seat = لا يتوفر مقعد إدخال Wayland
files-clipboard-worker-stopped = توقفت معالجة حافظة الملفات على نحو غير متوقع
files-clipboard-busy-unavailable = حافظة الملفات مشغولة أو غير متاحة. حاول مرة أخرى.
files-clipboard-no-files = لا توجد ملفات في الحافظة
files-clipboard-too-large = قائمة الملفات في الحافظة كبيرة جدًا
files-clipboard-invalid-location = تحتوي الحافظة على موقع ملف غير صالح. انسخ الملفات مرة أخرى.
files-clipboard-non-local = تحتوي قائمة الملفات على موقع ملف غير محلي

## Properties, playback and device removal

files-properties-too-many = تدعم الخصائص 64 عنصرًا كحد أقصى.
files-media-cancelled = أُلغي تحضير الوسائط.
files-media-no-video-output = إخراج الفيديو غير متاح.
files-media-cannot-play = تعذّر تشغيل هذه الوسائط. افتحها في تطبيقك المعتاد.
files-media-no-seek = الانتقال إلى موضع غير متاح لهذه الوسائط.
files-media-timed-out = انتهت مهلة تحضير الوسائط.
files-media-shut-down = أُغلق تشغيل الوسائط.
files-media-closing = ما زال تشغيل الوسائط قيد الإغلاق.
files-media-playback-stopped = توقف تشغيل الوسائط.
files-media-controls-busy = عناصر التحكم في الوسائط مشغولة.
files-removal-in-progress = توجد إزالة جهاز قيد التنفيذ بالفعل.
files-removal-wait = انتظر حتى تنتهي عمليات تطبيق الملفات والإجراءات المخصصة، أو ألغها، قبل إزالة جهاز.
files-removal-cancelled = أُلغي العمل قبل انتهاء إزالة الجهاز.
files-actions-wait-notifications = انتظر إشعارات الإجراءات المخصصة قبل إيقاف الخدمة.
files-actions-runtime-stopped-reply = توقفت خدمة الإجراءات المخصصة قبل أن ترد.
files-actions-runtime-busy = خدمة الإجراءات المخصصة مشغولة أو متوقفة.
files-app-work-pending = ما زال لدى تطبيق الملفات عمل مقبول أو نتائج غير محفوظة.
files-configuration-other-source = تنتمي هذه الإعدادات إلى مصدر محدد آخر.
files-configuration-worker-stopped = توقفت معالجة الإعدادات.

## Configuration checks of the toolbar, places and shortcuts

files-config-toolbar-location = يحتاج شريط الأدوات إلى حقل موقع واحد بالضبط و64 عنصرًا كحد أقصى
files-config-toolbar-unknown = عنصر غير معروف أو مكرر في شريط الأدوات
files-config-too-many-places = الحد الأقصى المدعوم هو 256 موقعًا
files-config-duplicate-place = موقع مضمّن مكرر
files-config-list-columns-invalid = عرض أعمدة القائمة خارج النطاق المدعوم
files-config-panes-invalid = عرض الأجزاء خارج النطاق المدعوم
files-config-bookmark-invalid = تحتاج الإشارة المرجعية إلى اسم ومجلد محلي بمسار مطلق
files-config-too-many-shortcuts = الحد الأقصى المدعوم هو ثمانية اختصارات لكل أمر
files-config-action-modifier = تحتاج الإجراءات المخصصة إلى اختصار يتضمن Ctrl أو Alt أو Super أو مفتاح وظيفة
files-config-reserved-keys = تبقى مفاتيح التحديد والتركيز وEscape وقائمة السياق ومفاتيح الكتابة دون مفتاح تعديل متاحة
files-config-shortcut-too-long = الاختصار طويل جدًا
files-config-modifier-invalid = مفتاح تعديل غير صالح في الاختصار
files-config-modifier-unsupported = مفتاح تعديل غير مدعوم في الاختصار
files-config-modifier-duplicate = مفتاح تعديل مكرر في الاختصار
files-config-accelerator-hint = استخدم اختصارًا مثل <Control><Shift>f أو F6
files-config-shortcut-conflict = يستخدم { $label } و{ $other } الاختصار نفسه ({ $binding })

## Custom action and configuration checks

files-action-invalid = إجراء مخصص غير صالح
files-action-needs-file = يتطلب %f تحديد ملف
files-action-needs-name = يتطلب %n تحديد ملف
files-config-defaults-read-only = يتعذّر تعديل الإعدادات الافتراضية المضمّنة
files-config-needs-parent = يحتاج ملف الإعدادات إلى مجلد أصل
files-config-too-many-actions = الحد الأقصى المدعوم هو 256 إجراءً مخصصًا

## Operation result summaries (facts joined with " · ")

files-report-completed = المكتمل: { $count }
files-report-failed = الفاشل: { $count }
files-report-skipped = المتخطى: { $count }
files-report-remaining = المتبقي: { $count }
files-report-cancelled = أُلغي
files-report-needs-attention = يحتاج إلى انتباهك
files-report-source-folders = { $count ->
    [zero] لا مجلدات مصدر للمراجعة
    [one] مجلد مصدر واحد للمراجعة
    [two] مجلدا مصدر للمراجعة
    [few] { $count } مجلدات مصدر للمراجعة
    [many] { $count } مجلد مصدر للمراجعة
   *[other] { $count } مجلد مصدر للمراجعة
}
files-report-attributes-omitted = { $count ->
    [zero] لا نسخ تنقصها سمات موسّعة
    [one] نسخة واحدة تنقصها سمات موسّعة
    [two] نسختان تنقصهما سمات موسّعة
    [few] { $count } نسخ تنقصها سمات موسّعة
    [many] { $count } نسخة تنقصها سمات موسّعة
   *[other] { $count } نسخة تنقصها سمات موسّعة
}
files-report-failed-handed-off = سُلّم العمل الفاشل
files-report-failed-abandoned = جرى التخلي عن العمل الفاشل
files-report-remaining-handed-off = سُلّم العمل المتبقي
files-report-remaining-abandoned = جرى التخلي عن العمل المتبقي
files-report-confirmed-portion = { $detail } · الجزء المؤكد؛ يحتاج العمل غير المكتمل إلى تسوية
files-report-handed-to-request = { $detail } · سُلّم العمل المتبقي إلى طلب آخر
files-report-restored = المستعاد: { $count }
files-report-trashed = المنقول إلى سلة المهملات: { $count }
files-report-deleted = المحذوف نهائيًا: { $count }
files-report-need-review = ما يحتاج إلى مراجعة: { $count }
files-report-not-started = ما لم يبدأ: { $count }

## Preview errors

files-preview-regular-only = يمكن معاينة الملفات العادية فقط
files-preview-too-large = يتجاوز الملف الحد المسموح للمعاينة
files-properties-access-changed = تغيّر العنصر أو أنه رابط؛ لم تتغيّر أذونات الوصول إليه.

files-picker-new-folder = مجلد جديد
files-picker-name-label = الاسم
files-picker-file-name = اسم الملف
files-picker-save-many = { $count ->
    [one] اختر مجلدًا لملف واحد
    [two] اختر مجلدًا لملفين
    [few] اختر مجلدًا لحفظ { $count } ملفات
    [many] اختر مجلدًا لحفظ { $count } ملفًا
   *[other] اختر مجلدًا لحفظ { $count } ملف
}
files-picker-file-type = نوع الملف
files-picker-read-only = فتح للقراءة فقط
files-picker-accept-open = فتح
files-picker-accept-save = حفظ
files-picker-folder-name = اسم المجلد
files-picker-overwrite-title = هل تريد استبدال الملفات الموجودة؟
files-picker-overwrite-question = الوجهة موجودة من قبل. هل تسمح للتطبيق باستبدالها؟
files-picker-overwrite-more = و{ $count } غيرها
files-picker-keep-choosing = متابعة الاختيار
files-picker-replace = استبدال
files-picker-review-replacement = استبدال…
files-picker-choose-existing-folder = اختر مجلدًا موجودًا
files-picker-select-file = حدد ملفًا
files-picker-select-type = حدد نوع الملف المطلوب
files-picker-one-file-name = أدخل اسم ملف واحدًا دون مسار مجلد
files-picker-choose-folder = اختر مجلدًا
files-picker-invalid-name = اسم ملف غير صالح
files-picker-distinct-names = يجب أن تكون أسماء الملفات المحفوظة مختلفة
files-picker-special-destination = الوجهة مجلد أو ملف خاص
files-picker-absolute-folder = اختر مجلدًا بمسار مطلق
files-picker-folder-changed = تغيّر موقع المجلد. اختره مرة أخرى.
files-picker-folder-name-rule = أدخل اسم مجلد واحدًا دون شرطة مائلة، بحد أقصى 255 بايتًا
files-picker-requested-by = بطلب من { $requester }
files-picker-existing = سيُطلب منك التأكيد قبل استبدال هذا الملف.
files-picker-local-folder = أدخل مجلدًا محليًا أو موقعًا موصولًا.

files-cloud-section = السحابة
files-cloud-space = المساحة
files-cloud-vault-space = { $name } (E2EE)
files-cloud-cached = مخزّن مؤقتًا
files-cloud-state-local = محلي
files-cloud-state-cloud = سحابي
files-cloud-state-conflict = تعارض
files-cloud-keep-offline = إبقاء دون اتصال
files-cloud-free-up-space = تحرير مساحة
files-cloud-sync-now = مزامنة الآن
files-cloud-compare = مقارنة
files-cloud-compare-conflict = مقارنة التعارض
files-cloud-keep-both = الاحتفاظ بكليهما
files-cloud-keep-both-versions = الاحتفاظ بالنسختين
files-cloud-resolve = حل
files-cloud-keep = احتفاظ
files-cloud-open = فتح
files-cloud-primary = رئيسي
files-cloud-history = السجل
files-cloud-versions = { $count ->
    [zero] لا إصدارات
    [one] إصدار واحد
    [two] إصداران
    [few] { $count } إصدارات
    [many] { $count } إصدارًا
   *[other] { $count } إصدار
}
files-cloud-preview = معاينة
files-cloud-restore = استعادة
files-cloud-synced = تمت المزامنة
files-cloud-vault-synced = خزنة E2EE · تمت المزامنة
files-cloud-conflicts-count = { $count ->
    [zero] لا تعارضات
    [one] تعارض واحد
    [two] تعارضان
    [few] { $count } تعارضات
    [many] { $count } تعارضًا
   *[other] { $count } تعارض
}
files-cloud-cached-total = المخزّن مؤقتًا: { $size }
