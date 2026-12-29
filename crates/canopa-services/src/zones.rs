//! Where time zones are: the tables of principal cities that tzdata installs.
use crate::geoclue::Place;

/// One row per zone; zones that only differ in the past share one.
pub const TABLE: &str = "/usr/share/zoneinfo/zone1970.tab";
/// One row per zone and country, so it also names the zones [`TABLE`] merges.
pub const COUNTRY_TABLE: &str = "/usr/share/zoneinfo/zone.tab";

/// A zone's principal location from `zone1970.tab`, in degrees.
fn coordinates(text: &str) -> Option<(f64, f64)> {
    // ±DDMM±DDDMM or ±DDMMSS±DDDMMSS.
    let split = text[1..].find(['+', '-'])? + 1;
    let (latitude, longitude) = text.split_at(split);
    let degrees = |part: &str, width: usize| -> Option<f64> {
        let sign = match part.as_bytes().first()? {
            b'+' => 1.0,
            b'-' => -1.0,
            _ => return None,
        };
        let digits = &part[1..];
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let (whole, rest) = digits.split_at_checked(width)?;
        let (minutes, seconds) = match rest.len() {
            2 => (rest, "0"),
            4 => rest.split_at(2),
            _ => return None,
        };
        let value = whole.parse::<f64>().ok()?
            + minutes.parse::<f64>().ok()? / 60.0
            + seconds.parse::<f64>().ok()? / 3600.0;
        Some(sign * value)
    };
    Some((degrees(latitude, 2)?, degrees(longitude, 3)?))
}

/// The zones of a table with the location of each.
fn entries(table: &str) -> impl Iterator<Item = ((f64, f64), &str)> {
    table
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split('\t').skip(1);
            Some((coordinates(fields.next()?)?, fields.next()?))
        })
}

/// The location of a zone's principal city.
pub fn city(table: &str, zone: &str) -> Option<Place> {
    let ((latitude, longitude), _) = entries(table).find(|(_, name)| *name == zone)?;
    Some(Place {
        latitude,
        longitude,
        accuracy: 0.0,
    })
}

/// The accepted zone whose principal city is nearest to `place`.
pub fn nearest(table: &str, place: Place, zones: &[String]) -> Option<String> {
    let radians = f64::to_radians;
    let distance = |(latitude, longitude): (f64, f64)| {
        // The haversine central angle; the radius does not matter here.
        let (a, b) = (radians(place.latitude), radians(latitude));
        let d_lat = b - a;
        let d_lon = radians(longitude - place.longitude);
        let h = (d_lat / 2.0).sin().powi(2) + a.cos() * b.cos() * (d_lon / 2.0).sin().powi(2);
        2.0 * h.sqrt().min(1.0).asin()
    };
    entries(table)
        .filter(|(_, zone)| zones.iter().any(|known| known == zone))
        .map(|(city, zone)| (distance(city), zone.to_owned()))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, zone)| zone)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "# comment\nFR,MC\t+4852+00220\tEurope/Paris\nJP\t+353916+1394441\tAsia/Tokyo\nUS\t+404251-0740023\tAmerica/New_York\tEastern\n";

    #[test]
    fn locations_map_to_the_nearest() {
        assert_eq!(
            coordinates("+4852+00220"),
            Some((48.0 + 52.0 / 60.0, 2.0 + 20.0 / 60.0))
        );
        let (lat, lon) = coordinates("+404251-0740023").unwrap();
        assert!((lat - 40.714).abs() < 0.01 && (lon + 74.006).abs() < 0.01);
        assert_eq!(coordinates("4852+00220"), None);
        let zones: Vec<String> = ["Europe/Paris", "Asia/Tokyo", "America/New_York"]
            .map(str::to_owned)
            .to_vec();
        let near = |latitude, longitude| {
            nearest(
                TABLE,
                Place {
                    latitude,
                    longitude,
                    accuracy: 0.0,
                },
                &zones,
            )
        };
        assert_eq!(near(50.85, 4.35).as_deref(), Some("Europe/Paris"));
        assert_eq!(near(34.69, 135.5).as_deref(), Some("Asia/Tokyo"));
        assert_eq!(near(42.36, -71.06).as_deref(), Some("America/New_York"));
        assert_eq!(
            nearest(
                TABLE,
                Place {
                    latitude: 0.0,
                    longitude: 0.0,
                    accuracy: 0.0
                },
                &[]
            ),
            None
        );
        let tokyo = city(TABLE, "Asia/Tokyo").unwrap();
        assert!((tokyo.latitude - 35.65).abs() < 0.01 && (tokyo.longitude - 139.75).abs() < 0.01);
        assert_eq!(city(TABLE, "Etc/UTC"), None);
    }
}
