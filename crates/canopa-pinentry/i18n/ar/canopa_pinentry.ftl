# Canopa: PIN and passphrase entry.
# Arabic translation: machine-assisted, needs review.

## Passphrase dialog. GnuPG's own title, description, prompt and button
## labels are shown as sent; these are Canopa's defaults and messages.

pinentry-title = Canopa Pinentry
pinentry-keyring-title = سلسلة مفاتيح Canopa
pinentry-window-title = { $name } · { $title }
pinentry-passphrase-required = عبارة المرور مطلوبة
pinentry-request-details = تفاصيل الطلب
pinentry-key-details = تفاصيل المفتاح
pinentry-confirm-passphrase = تأكيد عبارة المرور
pinentry-unlock-openpgp-key = فتح قفل مفتاح OpenPGP
pinentry-subtitle-unlock = يحتاج GnuPG إلى هذا المفتاح للمتابعة
pinentry-subtitle-repeat = أدخل عبارة المرور نفسها مرة أخرى
pinentry-subtitle-confirm = راجع هذا الطلب قبل المتابعة
pinentry-requested-by = بطلب من { $name }
pinentry-confirmation-required = التأكيد مطلوب
pinentry-message = الرسالة
pinentry-default-prompt = عبارة المرور:
pinentry-default-ok = متابعة
pinentry-default-cancel = إلغاء
pinentry-default-repeat-error = عبارتا المرور غير متطابقتين. حاول مرة أخرى.
pinentry-repeat-passphrase = تكرار عبارة المرور:
pinentry-repeat-password = تكرار كلمة المرور:
pinentry-details-back = العودة إلى الطلب
pinentry-details-next = الصفحة التالية (Page Down) · { $page } / { $count }
pinentry-details-previous = الصفحة السابقة (Page Up)
pinentry-hide-generated = إخفاء عبارة المرور المولّدة
pinentry-reveal-generated = إظهار عبارة المرور المولّدة
pinentry-quality-name = الجودة
pinentry-quality = { $name }: { $value }
pinentry-quality-rejected = { $name }: { $value } · يرفض الوكيل عبارة المرور هذه
pinentry-quality-unavailable = تقييم الوكيل للجودة غير متاح.
pinentry-requesting-generated = جارٍ طلب عبارة مرور من الوكيل…
pinentry-record-generated-first = أظهر عبارة المرور المولّدة ودوّنها قبل المتابعة.
pinentry-record-generated = أظهر عبارة المرور المولّدة هذه ودوّنها قبل المتابعة.
pinentry-generate-failed = تعذّر على الوكيل توليد عبارة مرور.
pinentry-constraint-limit = تتجاوز عبارة المرور الحد الذي يسمح به فحص الشروط لدى الوكيل. الحد بالبايت: { $limit }.
pinentry-checking-requirements = جارٍ التحقق من شروط الوكيل لعبارة المرور…
pinentry-check-failed = تعذّر التحقق من شروط الوكيل لعبارة المرور. حاول مرة أخرى أو ألغِ العملية.
pinentry-length-limit = الحد الأقصى لعدد أحرف عبارة المرور: { $limit }. رُفض الإدخال.

pinentry-create-passphrase = إنشاء عبارة مرور
pinentry-subtitle-new = تحمي مفتاحك. لا يمكن استرداد عبارة المرور إذا نسيتها.
pinentry-confirm-deletion = تأكيد الحذف
pinentry-unlock = فتح القفل
pinentry-fact-key = المفتاح
pinentry-fact-request = الطلب
pinentry-fact-requested-by = صاحب الطلب
pinentry-fact-requirements = الشروط
pinentry-strength-rejected = ضعيفة جدًا: لن يقبلها الوكيل
pinentry-strength-weak = ضعيفة: أضف كلمة أخرى لا صلة لها بما سبق
pinentry-strength-fair = مقبولة: أضف مزيدًا من الكلمات التي لا صلة بينها
pinentry-strength-good = جيدة: كلمة أخرى لا صلة لها بما سبق تجعلها أقوى
pinentry-strength-strong = عبارة مرور قوية
pinentry-strength-hint = عدة كلمات لا صلة بينها تكوّن عبارة مرور قوية
pinentry-incorrect-passphrase = عبارة المرور غير صحيحة. حاول مرة أخرى.
pinentry-subtitle-permanent = لا يمكن التراجع عن هذا الإجراء
pinentry-delete-key = حذف المفتاح السري؟
pinentry-incorrect-passphrase-left = { $count ->
    [zero] عبارة المرور غير صحيحة. لم تبقَ أي محاولة.
    [one] عبارة المرور غير صحيحة. بقيت محاولة واحدة.
    [two] عبارة المرور غير صحيحة. بقيت محاولتان.
    [few] عبارة المرور غير صحيحة. بقيت { $count } محاولات.
    [many] عبارة المرور غير صحيحة. بقيت { $count } محاولة.
   *[other] عبارة المرور غير صحيحة. بقيت { $count } محاولة.
}
pinentry-field-hint = تبقى عبارة المرور على هذا الحاسوب
