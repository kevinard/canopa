# Canopa: PIN and passphrase entry.
# Arabic translation: machine-assisted, needs review.

## Passphrase dialog. GnuPG's own title, description, prompt and button
## labels are shown as sent, except its untranslated stock ones; these are Canopa's defaults and messages.

pinentry-title = عبارة المرور
pinentry-keyring-title = سلسلة المفاتيح
pinentry-window-title = { $name } · { $title }
pinentry-passphrase-required = عبارة المرور مطلوبة
pinentry-pin-required = رمز PIN مطلوب
pinentry-request-details = تفاصيل الطلب
pinentry-key-details = تفاصيل المفتاح
pinentry-confirm-passphrase = تأكيد عبارة المرور
pinentry-unlock-openpgp-key = فتح قفل مفتاح OpenPGP
pinentry-key-id = معرّف المفتاح
pinentry-subtitle-unlock = يحتاج GnuPG إلى هذا المفتاح للمتابعة
pinentry-subtitle-repeat = أدخل عبارة المرور نفسها مرة أخرى
pinentry-subtitle-repeat-empty = اتركها فارغة مرة أخرى لعدم استخدام عبارة مرور
pinentry-subtitle-confirm = راجع هذا الطلب قبل المتابعة
pinentry-requested-by = بطلب من { $name }
pinentry-confirmation-required = التأكيد مطلوب
pinentry-message = الرسالة
pinentry-default-prompt = عبارة المرور:
pinentry-default-ok = متابعة
pinentry-default-cancel = إلغاء
pinentry-default-repeat-error = عبارتا المرور غير متطابقتين. حاول مرة أخرى.
pinentry-repeat-passphrase = تكرار عبارة المرور:
pinentry-details-back = رجوع
pinentry-back = رجوع
pinentry-quality-name = الجودة
pinentry-quality-unavailable = تعذّر تقدير قوة عبارة المرور هذه.
pinentry-requesting-generated = جارٍ توليد عبارة مرور…
pinentry-record-generated-first = أظهر عبارة المرور المولّدة ودوّنها قبل المتابعة.
pinentry-record-generated = أظهر عبارة المرور المولّدة هذه ودوّنها قبل المتابعة
pinentry-record-revealed = دوّن عبارة المرور هذه قبل المتابعة
pinentry-generate-failed = تعذّر توليد عبارة مرور.
pinentry-constraint-limit = أطول من أن يمكن التحقق منها. الحد بالبايت: { $limit }.
pinentry-checking-requirements = جارٍ التحقق من عبارة المرور…
pinentry-check-failed = تعذّر التحقق من عبارة المرور. حاول مرة أخرى أو ألغِ العملية.
pinentry-length-limit = أطول من اللازم. الحد الأقصى لعدد الأحرف: { $limit }.

pinentry-create-passphrase = إنشاء عبارة مرور
pinentry-subtitle-new = تحمي مفتاحك، ولا يمكن استردادها إذا نسيتها
pinentry-subtitle-forgotten = لا يمكن استرداد عبارة المرور إذا نسيتها
pinentry-confirm-deletion = تأكيد الحذف
pinentry-unlock = فتح القفل
pinentry-fact-key = المفتاح
pinentry-fact-request = الطلب
pinentry-fact-requested-by = الطلب من
pinentry-fact-requirements = الشروط
pinentry-strength-rejected = أضعف من أن تُقبل: أضف كلمات لا صلة بينها
pinentry-strength-weak = ضعيفة: أضف مزيدًا من الكلمات التي لا صلة بينها
pinentry-strength-fair = مقبولة: أضف كلمة أخرى لا صلة لها بما سبق
pinentry-strength-good = جيدة: كلمة أخرى لا صلة لها بما سبق تجعلها أقوى
pinentry-strength-strong = عبارة مرور قوية
pinentry-strength-hint = عدة كلمات لا صلة بينها تكوّن عبارة مرور قوية
pinentry-incorrect-passphrase = عبارة المرور غير صحيحة. حاول مرة أخرى.
pinentry-subtitle-permanent = لا يمكن التراجع عن هذا الإجراء
pinentry-delete-key = حذف المفتاح السري؟
pinentry-delete = حذف المفتاح
pinentry-generate = توليد عبارة مرور
pinentry-incorrect-passphrase-left = { $count ->
    [zero] عبارة المرور غير صحيحة. لم تبقَ أي محاولة.
    [one] عبارة المرور غير صحيحة. بقيت محاولة واحدة.
    [two] عبارة المرور غير صحيحة. بقيت محاولتان.
    [few] عبارة المرور غير صحيحة. بقيت { $count } محاولات.
    [many] عبارة المرور غير صحيحة. بقيت { $count } محاولة.
   *[other] عبارة المرور غير صحيحة. بقيت { $count } محاولة.
}
pinentry-incorrect-pin = رمز PIN غير صحيح. حاول مرة أخرى.
pinentry-incorrect-pin-left = { $count ->
    [zero] رمز PIN غير صحيح. لم تبقَ أي محاولة.
    [one] رمز PIN غير صحيح. بقيت محاولة واحدة.
    [two] رمز PIN غير صحيح. بقيت محاولتان.
    [few] رمز PIN غير صحيح. بقيت { $count } محاولات.
    [many] رمز PIN غير صحيح. بقيت { $count } محاولة.
   *[other] رمز PIN غير صحيح. بقيت { $count } محاولة.
}
pinentry-generated-long = عدد الأحرف: { $count }. استخدم مفاتيح الأسهم لرؤيتها كلها.
