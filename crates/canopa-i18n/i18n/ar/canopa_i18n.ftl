# Canopa shared formatting: units, durations and relative times.
# Arabic translation: machine-assisted, needs review.

format-percent = { $value }%

format-size-bytes = { $count ->
    [zero] { $value } بايت
    [one] { $value } بايت
    [two] { $value } بايت
    [few] { $value } بايتات
    [many] { $value } بايتًا
   *[other] { $value } بايت
}
format-size-kib = { $value } KiB
format-size-mib = { $value } MiB
format-size-gib = { $value } GiB
format-size-tib = { $value } TiB
format-size-kb = { $value } kB
format-size-mb = { $value } MB
format-size-gb = { $value } GB
format-size-tb = { $value } TB
format-size-pb = { $value } PB

format-duration-seconds = { $seconds } ث
format-duration-minutes = { $minutes } د
format-duration-hours = { $hours } س
format-duration-hours-minutes = { $hours } س { $minutes } د

format-relative-now = الآن
format-relative-minutes-ago = { $count ->
    [zero] قبل { $count } دقيقة
    [one] قبل دقيقة واحدة
    [two] قبل دقيقتين
    [few] قبل { $count } دقائق
    [many] قبل { $count } دقيقة
   *[other] قبل { $count } دقيقة
}
format-relative-hours-ago = { $count ->
    [zero] قبل { $count } ساعة
    [one] قبل ساعة واحدة
    [two] قبل ساعتين
    [few] قبل { $count } ساعات
    [many] قبل { $count } ساعة
   *[other] قبل { $count } ساعة
}
format-relative-days-ago = { $count ->
    [zero] قبل { $count } يوم
    [one] أمس
    [two] قبل يومين
    [few] قبل { $count } أيام
    [many] قبل { $count } يومًا
   *[other] قبل { $count } يوم
}
format-relative-months-ago = { $count ->
    [zero] قبل { $count } شهر
    [one] الشهر الماضي
    [two] قبل شهرين
    [few] قبل { $count } أشهر
    [many] قبل { $count } شهرًا
   *[other] قبل { $count } شهر
}
format-relative-years-ago = { $count ->
    [zero] قبل { $count } سنة
    [one] السنة الماضية
    [two] قبل سنتين
    [few] قبل { $count } سنوات
    [many] قبل { $count } سنة
   *[other] قبل { $count } سنة
}
format-relative-minutes-ahead = { $count ->
    [zero] خلال { $count } دقيقة
    [one] خلال دقيقة واحدة
    [two] خلال دقيقتين
    [few] خلال { $count } دقائق
    [many] خلال { $count } دقيقة
   *[other] خلال { $count } دقيقة
}
format-relative-hours-ahead = { $count ->
    [zero] خلال { $count } ساعة
    [one] خلال ساعة واحدة
    [two] خلال ساعتين
    [few] خلال { $count } ساعات
    [many] خلال { $count } ساعة
   *[other] خلال { $count } ساعة
}
format-relative-days-ahead = { $count ->
    [zero] خلال { $count } يوم
    [one] غدًا
    [two] خلال يومين
    [few] خلال { $count } أيام
    [many] خلال { $count } يومًا
   *[other] خلال { $count } يوم
}
format-relative-months-ahead = { $count ->
    [zero] خلال { $count } شهر
    [one] الشهر القادم
    [two] خلال شهرين
    [few] خلال { $count } أشهر
    [many] خلال { $count } شهرًا
   *[other] خلال { $count } شهر
}
format-relative-years-ahead = { $count ->
    [zero] خلال { $count } سنة
    [one] السنة القادمة
    [two] خلال سنتين
    [few] خلال { $count } سنوات
    [many] خلال { $count } سنة
   *[other] خلال { $count } سنة
}
