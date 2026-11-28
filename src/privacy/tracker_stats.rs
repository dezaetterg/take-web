//! Re-exports the shared tracker classifier from `takeweb-privacy`.

pub use takeweb_privacy::tracker_classify::classify_tracker;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_tracker() {
        assert_eq!(
            classify_tracker("https://www.google-analytics.com/analytics.js"),
            Some((
                "google-analytics.com".to_string(),
                "Google Analytics".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://connect.facebook.net/en_US/fbevents.js"),
            Some((
                "facebook.net".to_string(),
                "Meta Pixel & Social".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://mc.yandex.ru/metrika/tag.js"),
            Some(("mc.yandex.ru".to_string(), "Yandex Metrika".to_string()))
        );
        assert_eq!(
            classify_tracker("https://c.clarity.ms/s/0.7.20/clarity.js"),
            Some(("clarity.ms".to_string(), "Microsoft Clarity".to_string()))
        );
        assert_eq!(
            classify_tracker("/gen_204?s=web&t=42"),
            Some((
                "google.com/gen_204".to_string(),
                "Google Telemetry (gen_204)".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://www.google.com/gen_204?s=web"),
            Some((
                "google.com/gen_204".to_string(),
                "Google Telemetry (gen_204)".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://ogads-pa.clients6.google.com/v1/user"),
            Some((
                "ogads-pa.clients6.google.com".to_string(),
                "Google Ad Personalization".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://rs.fullstory.com/rec/bundle"),
            Some((
                "fullstory.com".to_string(),
                "Session Replay Telemetry".to_string()
            ))
        );
        assert_eq!(
            classify_tracker("https://ib.adnxs.com/ut/v3"),
            Some((
                "adnxs.com".to_string(),
                "Programmatic Ad Exchange".to_string()
            ))
        );
        assert_eq!(classify_tracker("https://github.com/rust-lang/rust"), None);
    }
}
