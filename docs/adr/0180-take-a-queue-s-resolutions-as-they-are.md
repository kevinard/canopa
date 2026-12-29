# 0180. Take a CUPS queue's resolutions as they are

Status: accepted

## Context

CUPS writes the driver of a driverless queue from what the printer reports. That driver
names only the printer's default resolution, so a printer with 300, 600 and 600×1200 dpi
offers one choice in the Print dialog. CUPS also reads legacy resolutions as dpi, so
values in dots per centimetre never reach the dialog. Both are upstream behaviour
(`cups/ppd-cache.c`, `scheduler/printers.c`).

Two ways around it were considered: changing the scheduler or its driver generator in
the `kevinard/cups` fork, which would make Canopa ship a print service; or asking the
printer itself, which adds a network request to every dialog and offers choices the
queue's filters then ignore.

## Decision

The queue decides which resolutions exist. When CUPS generated the driver and only one
resolution is left, the dialog says that the printer may support others. The defect is
to be reported to OpenPrinting.

## Consequences

People who need another resolution choose a different print quality, which the generated
driver maps to the printer's resolutions, or set the queue up with the manufacturer's
driver. If CUPS starts to list them, the choices appear without a change in Canopa.
