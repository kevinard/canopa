# Canopa Session lock and wallpaper.
# Arabic translation: machine-assisted, needs review.

## Lock screen

lock-title = قفل Canopa
lock-heading = فتح قفل الجلسة
lock-subtitle = أدخل كلمة المرور لفتح القفل
lock-unlock = فتح القفل
lock-try-again = إعادة المحاولة
lock-starting-authentication = جارٍ بدء المصادقة…
lock-timed-out = انتهت مهلة المصادقة. اضغط Enter لإعادة المحاولة.
lock-could-not-start = تعذّر بدء المصادقة. اضغط Enter لإعادة المحاولة.
lock-failed = كلمة المرور غير صحيحة. حاول مرة أخرى.
lock-cancelled = أُلغيت المصادقة. اضغط Enter لإعادة المحاولة.
lock-password-change-required = يلزم تغيير كلمة المرور
lock-password-expired = انتهت صلاحية كلمة المرور. غيّرها لفتح القفل، أو ألغِ لإبقاء الجلسة مقفلة.
lock-change-password = تغيير كلمة المرور
lock-cancel-password-change = إلغاء تغيير كلمة المرور
lock-change-password-shortcut = تغيير كلمة المرور · Enter
lock-cancel-shortcut = إلغاء · Escape

## Wallpaper picker

wallpaper-title = خلفية الشاشة في Canopa
wallpaper-apply = تطبيق الخلفية
wallpaper-applying = جارٍ التطبيق…
wallpaper-close = إغلاق
wallpaper-selection = خلفية الشاشة  ·  { $name }  ·  { $position } من { $count }
wallpaper-all-monitors = كل الشاشات
wallpaper-previous-image = الصورة السابقة   · ←
wallpaper-next-image = الصورة التالية   · →
wallpaper-monitor = الشاشة: { $output }   · ↑/↓
wallpaper-fit = الملاءمة: { $fit }   · F
wallpaper-fit-fill = ملء
wallpaper-fit-fit = احتواء
wallpaper-fit-stretch = تمديد
wallpaper-fit-center = توسيط
wallpaper-close-shortcut = إغلاق   · Escape
wallpaper-applying-message = جارٍ تطبيق خلفية الشاشة…
wallpaper-preparing-preview = جارٍ تجهيز معاينة الشاشة…
wallpaper-preview-hint = Enter للتطبيق والحفظ · Tab للتحديد · F5 للتحديث
wallpaper-preview-failed = تعذّرت معاينة هذه الصورة. اختر صورة أخرى.
wallpaper-applied = طُبّقت خلفية الشاشة وحُفظت
wallpaper-apply-failed = فشل تغيير خلفية الشاشة؛ أُبقي على الخلفية السابقة
wallpaper-none-found = لم يُعثر على صور في مجلد الصور ولا في الخلفيات المثبّتة. اختر ملف صورة بدلًا من ذلك.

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
