# Canopa Session lock and wallpaper.
# Arabic translation: machine-assisted, needs review.

## Lock screen

lock-title = قفل Canopa
lock-heading = فتح قفل الجلسة
lock-subtitle = أدخل كلمة المرور لفتح القفل
lock-unlock = فتح القفل
lock-continue = متابعة
lock-timed-out = استغرق التحقق وقتًا طويلًا. حاول مرة أخرى.
lock-could-not-start = يتعذّر التحقق من كلمة المرور الآن. حاول مرة أخرى.
lock-failed = كلمة المرور غير صحيحة. حاول مرة أخرى.
lock-cancelled = أُلغي تغيير كلمة المرور
lock-password-change-required = يلزم تغيير كلمة المرور
lock-password-expired = انتهت صلاحية كلمة المرور. غيّرها لفتح القفل، أو ألغِ لإبقاء الجلسة مقفلة.
lock-change-password = تغيير كلمة المرور
lock-cancel = إلغاء

## Wallpaper picker

wallpaper-title = خلفية الشاشة
wallpaper-yours = صورك
wallpaper-installed = المثبّتة
wallpaper-add = إضافة صور…
wallpaper-filter = الصور
wallpaper-default-picture = Canopa
wallpaper-solid-color = لون واحد
wallpaper-mixed = مختلفة على كل شاشة
wallpaper-displays = الشاشات
wallpaper-all-displays = كل الشاشات
wallpaper-fit = الملاءمة
wallpaper-fit-fill = ملء
wallpaper-fit-fit = احتواء
wallpaper-fit-stretch = تمديد
wallpaper-fit-center = توسيط
wallpaper-revert = استعادة
wallpaper-revert-all = استعادة الكل
wallpaper-looking = جارٍ البحث عن صور…
wallpaper-slideshow = عرض الشرائح
wallpaper-slideshow-ends = اختيار صورة يوقف عرض الشرائح على كل الشاشات
wallpaper-unavailable = خدمة خلفية الشاشة لا تعمل
wallpaper-start = بدء
wallpaper-retry = إعادة المحاولة
wallpaper-starting = جارٍ البدء…
wallpaper-start-failed = تعذّر بدء خدمة خلفية الشاشة
wallpaper-picture-failed = تعذّر عرض هذه الصورة
wallpaper-change-failed = تعذّر تغيير خلفية الشاشة
wallpaper-add-failed = تعذّرت إضافة هذه الصور
wallpaper-add-some-failed = تعذّرت إضافة بعض الصور

## canopa-session
session-already-running = توجد جلسة رسومية قيد التشغيل بالفعل؛ سجّل الخروج قبل بدء Canopa
session-not-installed = ثبّت أولًا حزمتي سطح مكتب Canopa والمركّب الخاص به

## canopa-idle
idle-not-installed = { $program } غير مثبّت في PATH
idle-already-running = مشرف الخمول في Canopa يعمل بالفعل على شاشة العرض هذه
idle-locker-missing = ثبّت canopa-lock بجانب canopa-idle
idle-coordinator-unavailable = خدمة القفل ومراقبة السكون في Canopa لا تعمل في الجلسة المحددة؛ ابدأ canopa-lock.service أولًا
idle-suspend-timeout = انتهت مهلة طلب التعليق
idle-config-missing = لا توجد إعدادات لـ Stasis؛ أنشئها بالأمر canopa idle init
idle-config-invalid = يجب أن تكون إعدادات Stasis ملفًا عاديًا لا يتجاوز 1 MiB
idle-stasis-exited = توقّف Stasis: { $status }
idle-coordinator-stopped = توقّفت خدمة القفل ومراقبة السكون في Canopa
