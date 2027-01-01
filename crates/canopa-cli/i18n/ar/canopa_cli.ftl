# Canopa Command-line interface.
# Arabic translation: machine-assisted, needs review.

## Help

cli-about = أدوات سطح المكتب Canopa
cli-settings-about = فتح إعدادات Canopa للأجهزة والمظهر والنظام وتفضيلات سطح المكتب
cli-screenshot-about = تحديد جزء من الشاشة والرسم عليه، ثم نسخه أو حفظه
cli-wallpaper-about = خدمة خلفية الشاشة وعناصر التحكم المباشر في الصور
cli-lock-about = قفل آمن للجلسة؛ مرّر preview أو --help لأدوات العرض
cli-greeter-about = واجهة رسومية لتسجيل الدخول عبر greetd مع أدوات المعاينة
cli-polkit-about = وكيل مصادقة رسومي لـ polkit مع أدوات المعاينة
cli-pinentry-about = مربع حوار GnuPG لإدخال رمز PIN أو عبارة المرور مع أدوات المعاينة
cli-night-light-about = ألوان شاشة أدفأ: on أو off أو toggle أو status
cli-idle-about = قفل الجلسة وإطفاء الشاشات وتعليق الحاسوب عندما لا يستخدمه أحد
cli-config-about = فحص إعدادات Canopa أو ترحيلها
cli-config-check-about = فحص جميع المخططات المعنية. عند عدم تحديد ملف، يُستخدم ترتيب البحث المعتاد
cli-config-check-file = ملف Canopa المشترك (لا يُفسَّر أبدًا كملف قديم)
cli-config-check-show-source = طباعة تشخيصات المخططات المحلية، وقد تتضمن محتوى الإعدادات
cli-config-migrate-about = تغليف المصادر القديمة المحددة وفحص جميع المخططات ثم إنشاء ملف جديد
cli-config-migrate-long-about = تغليف المصادر القديمة المحددة وفحص جميع المخططات ثم إنشاء ملف جديد.
    المكوّن الذي لا يُذكر يستخدم إعداداته الافتراضية المضمّنة. لا تُستبدل الملفات الموجودة أبدًا.

## Messages

cli-check-failed = فشل فحص الإعدادات
cli-migrate-no-source = حدّد مصدرًا قديمًا واحدًا على الأقل
cli-migrate-too-large = يتجاوز الحجم الكلي للإعدادات 1 MiB
cli-migrate-rejected = رفض مخطط أحد المكوّنات الترحيل
cli-migrate-created = أُنشئ { $path }. ثبّت هذا الملف المقترح في مسار الإعدادات المشترك (أو حدّده صراحةً)، ثم أعد تشغيل Canopa Shell وأعد تحميل Notify.
cli-no-installation-directory = تعذّر العثور على مجلد التثبيت
cli-validator-cannot-run = تعذّر تشغيل مدقّق المكوّن
cli-validator-invalid-report = أعاد مدقّق المكوّن تقريرًا غير صالح
cli-validator-wrong-owner = أعاد مدقّق المكوّن مالكًا خاطئًا للمخطط
cli-validator-inconsistent = أعاد مدقّق المكوّن نتيجة غير متسقة
cli-install-all-executables = ثبّت جميع ملفات Canopa التنفيذية بجانب الملف التنفيذي canopa
cli-output-no-parent = يحتاج ملف الإخراج إلى مجلد يحتويه
cli-output-exists = ملف الإخراج موجود بالفعل أو تعذّر إنشاؤه
cli-show-source-copy = { $component }: { $path } (تشير التشخيصات إلى نسخة مؤقتة غير قابلة للتغيير)
