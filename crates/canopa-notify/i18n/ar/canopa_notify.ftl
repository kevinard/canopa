# Canopa Notifications.
# Arabic translation: machine-assisted, needs review.

## Banners

notify-banner-window-title = لافتات الإشعارات
notify-banner-region = إشعارات Canopa Notify
notify-banner-announcement = { $app }: { $summary }. { $body }
notify-banner-dismiss = إغلاق الإشعار
notify-banner-open = فتح الإشعار
notify-reply-placeholder = رد…
notify-reply-send = إرسال
notify-reply-cancel = إلغاء
notify-hidden-summary = إشعار جديد
notify-lock-unnamed-app = تطبيق
notify-unverified-app = { $app } (غير موثّق)

## Buttons Notify labels when an application sends a portal button with a
## known purpose but no label.

notify-portal-reply = رد
notify-portal-answer = الرد على المكالمة
notify-portal-decline = رفض
notify-portal-hang-up = إنهاء المكالمة
notify-portal-speaker-on = تشغيل مكبر الصوت
notify-portal-speaker-off = إيقاف مكبر الصوت

## Notification Center

notify-center-title = الإشعارات
notify-center-settings-title = إعدادات الإشعارات
notify-center-title-dnd = الإشعارات · عدم الإزعاج: { $state }
notify-center-title-suppressed = الإشعارات · { $suppression }
notify-center-received = وقت الوصول
notify-center-unread = غير مقروء
notify-center-unknown-app = تطبيق غير معروف
notify-center-reply = رد…
notify-center-open = فتح الإشعار
notify-center-dismiss = إغلاق
notify-center-mark-read = تمييز كمقروء
notify-center-remove = إزالة
notify-center-clear-active = مسح الإشعارات النشطة
notify-center-delete-history = حذف سجل الإشعارات
notify-center-mark-all-read = تمييز الكل كمقروء
notify-center-clear-all = مسح الكل
notify-center-undo-clear = تراجع عن المسح
notify-center-app-permission = إذن التطبيق
notify-center-category-permission = الفئة: { $category }
notify-center-first-page = الصفحة الأولى
notify-center-next-page = الصفحة التالية
notify-center-previous-page = الصفحة السابقة
notify-center-settings = الإعدادات
notify-center-empty = لا إشعارات
notify-center-empty-body = تظهر الإشعارات الجديدة هنا.
notify-center-back = الرجوع إلى الإشعارات
notify-center-group-by-app = تجميع حسب التطبيق
notify-center-timeline = إظهار الترتيب الزمني
notify-center-action-too-large = يتجاوز أحد إجراءات الإشعارات المخزّنة حد العرض.
notify-center-item-too-large = يتجاوز أحد الإشعارات المخزّنة حد العرض.
notify-center-daemon-unavailable = خدمة Canopa Notify غير متاحة على { $socket }: { $error }
notify-center-stream-invalid = انتهى بث مركز الإشعارات بإطار غير صالح أو غير مكتمل؛ أعد فتح اللوحة.
notify-center-too-many-subscriptions = اشتراكات كثيرة جدًا في مركز الإشعارات؛ أغلق لوحة ثم أعد المحاولة.
notify-center-too-large = يتجاوز مركز الإشعارات حد العرض البالغ 1 MiB؛ استخدم عناصر التحكم في سجل الإشعارات.

## Delivery choices: per-application options in the Center.

notify-permission-allow = سماح
notify-permission-silence = إسكات
notify-permission-drop = حظر
notify-delivery = التسليم
notify-delivery-allow = إظهار اللافتات
notify-delivery-silence = حفظ بصمت
notify-delivery-drop = حظر

## Grouped view

notify-group-summary = { $count ->
    [zero] لا إشعارات
    [one] إشعار واحد
    [two] إشعاران
    [few] { $count } إشعارات
    [many] { $count } إشعارًا
   *[other] { $count } إشعار
}
notify-group-summary-unread = { $count ->
    [zero] لا إشعارات
    [one] إشعار واحد
    [two] إشعاران
    [few] { $count } إشعارات
    [many] { $count } إشعارًا
   *[other] { $count } إشعار
} · { $unread } غير مقروء
notify-group-show = إظهار
notify-group-collapse = طي
notify-group-more = { $count ->
    [zero] و{ $count } أخرى
    [one] وإشعار آخر
    [two] وإشعاران آخران
    [few] و{ $count } إشعارات أخرى
    [many] و{ $count } إشعارًا آخر
   *[other] و{ $count } إشعار آخر
}

## Snooze

notify-snooze = تأجيل
notify-snooze-minutes = { $count ->
    [zero] { $count } دقيقة
    [one] دقيقة واحدة
    [two] دقيقتان
    [few] { $count } دقائق
    [many] { $count } دقيقة
   *[other] { $count } دقيقة
}
notify-snooze-hours = { $count ->
    [zero] { $count } ساعة
    [one] ساعة واحدة
    [two] ساعتان
    [few] { $count } ساعات
    [many] { $count } ساعة
   *[other] { $count } ساعة
}
notify-snooze-tomorrow = غدًا
notify-snoozed-count = { $count ->
    [zero] لا إشعارات مؤجلة
    [one] إشعار مؤجل واحد
    [two] إشعاران مؤجلان
    [few] { $count } إشعارات مؤجلة
    [many] { $count } إشعارًا مؤجلًا
   *[other] { $count } إشعار مؤجل
}
notify-snoozed-show = إظهار
notify-snoozed-hide = إخفاء
notify-snoozed-until = حتى { $until }
notify-snoozed-wake = إظهار الآن

## Do Not Disturb

notify-dnd-title = عدم الإزعاج
notify-dnd-off = متوقف
notify-dnd-on = مفعّل
notify-dnd-on-until = مفعّل حتى { $until }
notify-dnd-scheduled = مفعّل (حسب الجدول)
notify-dnd-scheduled-until = مفعّل (حسب الجدول) حتى { $until }
notify-dnd-for-hour = لمدة ساعة واحدة
notify-dnd-until-tomorrow = حتى الغد
notify-dnd-with-suppression = { $state } · { $suppression }
notify-suppression-fullscreen = ملء الشاشة: تُحفظ اللافتات بصمت
notify-suppression-sharing = مشاركة الشاشة: اللافتات مخفية
