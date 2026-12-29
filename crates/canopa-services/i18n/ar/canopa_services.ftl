# Canopa: System services.
# Arabic translation: machine-assisted, needs review.

## Errors shown by the Shell and Settings when a system service fails.
## Lower-case ones may follow a short context such as "Bluetooth: ".

services-error-unavailable = الخدمة غير متاحة
services-error-not-authorized = الطلب غير مصرّح به
services-error-timed-out = لم تستجب الخدمة في الوقت المحدد
services-error-changed = تغيّر الهدف

## Audio (PulseAudio/PipeWire), shown in the Shell's sound panel.

services-audio-busy = عناصر التحكم في الصوت مشغولة أو غير متاحة.
services-audio-timed-out = انتهت مهلة عملية الصوت.
services-audio-controls-unavailable = عناصر التحكم في الصوت غير متاحة.
services-audio-unavailable = الصوت غير متاح.
services-audio-no-response = لم يستجب خادم الصوت.
services-audio-too-many-devices = عدد أجهزة الصوت كبير جدًا.
services-audio-read-failed = تعذّرت قراءة أجهزة الصوت.
services-audio-connection-changed = تغيّر اتصال الصوت. اختر جهازًا حاليًا.
services-audio-device-gone = لم يعد جهاز الصوت متاحًا. اختر جهازًا حاليًا.
services-audio-invalid-channels = مستويات قنوات الصوت غير صالحة.
services-audio-volume-out-of-range = يجب أن يكون مستوى الصوت بين 0% و100%.
services-audio-rejected = رفض خادم الصوت التغيير.
services-audio-no-default-sink = مخرج الصوت الافتراضي غير متاح
services-audio-adjustment-rejected = رفض خادم الصوت ضبط مستوى الصوت
services-audio-adjustment-timed-out = انتهت مهلة ضبط الصوت
services-audio-unknown-application = تطبيق غير معروف
services-audio-meter-stream = مستوى الإدخال

## Media players (MPRIS), shown in the Shell's media controls.

services-mpris-changed = تغيّر مشغّل الوسائط أو المقطع؛ حاول مرة أخرى
services-mpris-unsupported = لا يدعم مشغّل الوسائط عنصر التحكم هذا
services-mpris-invalid = أرسل مشغّل الوسائط معلومات غير صالحة ({ $detail })

## Session actions (logind).

services-logind-unavailable = مدير تسجيل الدخول غير متاح
services-logind-blocked = تمنعه تطبيقات
services-logind-timed-out = لم يستجب مدير تسجيل الدخول في الوقت المحدد
services-logind-refused = رفض مدير تسجيل الدخول الطلب.
services-lid-inhibitor-reason = يتبع إغلاق الغطاء الاختيار المحدد في إعدادات Canopa

## Devices and secrets

services-bluetooth-unnamed-device = جهاز بلا اسم
services-secret-wep-key = مفتاح WEP
services-secret-wifi-password = كلمة مرور Wi-Fi
services-secret-private-key-password = كلمة مرور المفتاح الخاص
services-secret-password = كلمة المرور
services-secret-wireguard-key = مفتاح WireGuard الخاص
services-secret-vpn-password = كلمة مرور VPN
services-logind-inhibitor = { $who }: { $why }
