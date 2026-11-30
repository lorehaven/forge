use crate::support::*;
use songbook_service::index::songs::upsert_song;
use songbook_service::titles::{matches, names_artist};
use songbook_service::youtube::{
    age_restricted, best_of, has_word, music_picks, score_video, songs_to_look_up, throttled,
};

#[quench_test::test]
fn words_match_whole_words_only() {
    assert!(has_word("Song (Live at X)", "live"));
    assert!(has_word("Song - Sped Up", "sped up"));
    assert!(!has_word("Deliver", "live"));
    assert!(has_word("Remix!", "remix"));
    assert!(!has_word("Mixtape", "mix"));
}

#[quench_test::test]
fn the_error_texts_are_told_apart() {
    assert!(age_restricted("ERROR: Sign in to confirm your age"));
    assert!(age_restricted("This video is age-restricted"));
    assert!(age_restricted("age restricted"));
    assert!(!age_restricted("HTTP Error 429: Too Many Requests"));
    assert!(throttled("HTTP Error 429: Too Many Requests"));
    assert!(throttled("something HTTP Error 403: Forbidden"));
    assert!(!throttled("Video unavailable"));
}

#[quench_test::test]
fn the_artists_topic_channel_with_the_right_length_beats_an_unofficial_upload() {
    let topic = parse(
        r#"{"id": "a", "title": "Never Leave Me Alone", "channel": "Nate Dogg - Topic", "duration": 250, "view_count": 1000}"#,
    );
    let (score, official) = score_video(&topic, "Nate Dogg", "Never Leave Me Alone", Some(250));
    assert!(official);
    assert!((score - (5.0 + 2.0 + 3.0)).abs() < 0.01, "{score}");

    let fan = parse(
        r#"{"id": "b", "title": "Never Leave Me Alone (Live) official", "channel": "Some Fan", "duration": 300, "view_count": 500000000}"#,
    );
    let (fan_score, fan_official) =
        score_video(&fan, "Nate Dogg", "Never Leave Me Alone", Some(250));
    assert!(!fan_official);
    assert!(fan_score < 4.0, "{fan_score}");

    let (best, accepted) = best_of(
        &[fan, topic],
        &names(&["Nate Dogg"]),
        "Never Leave Me Alone",
        Some(250),
    )
    .unwrap();
    assert!(accepted);
    assert_eq!(
        (best.url.as_str(), best.channel.as_str(), best.official),
        (
            "https://www.youtube.com/watch?v=a",
            "Nate Dogg - Topic",
            true
        )
    );
    // nothing good enough: the best is returned but not accepted
    let (_, accepted) = best_of(
        &[parse(r#"{"id": "c", "title": "Other", "channel": "x"}"#)],
        &names(&["Nate Dogg"]),
        "Never Leave Me Alone",
        None,
    )
    .unwrap();
    assert!(!accepted);
    assert!(best_of(&[], &names(&["a"]), "b", None).is_none());
}

#[quench_test::test]
async fn songs_to_look_up_skip_links_manual_links_and_misses_unless_asked() {
    if !have_database() {
        return;
    }
    let dir = Scratch::new();
    let index = index_in(&dir).await;
    index
        .run(async |db| {
            let mut ids: Vec<i64> = Vec::new();
            for (i, t) in ["One", "Two", "Three", "Four"].iter().enumerate() {
                ids.push(
                    upsert_song(
                        db,
                        &[(1, "Nas".to_string())],
                        t,
                        None,
                        i64::try_from(i).unwrap() + 1,
                    )
                    .await?,
                );
            }
            let other = upsert_song(db, &[(2, "AZ".to_string())], "Five", None, 9).await?;
            db.execute(
                "UPDATE songs SET yt_status = 'ok', yt_url = 'u' WHERE id = ?",
                &[songbook_service::index::int(ids[0])],
            )
            .await?;
            db.execute(
                "UPDATE songs SET yt_status = 'miss' WHERE id = ?",
                &[songbook_service::index::int(ids[1])],
            )
            .await?;
            db.execute(
                "UPDATE songs SET yt_manual = 1, yt_status = 'ok' WHERE id = ?",
                &[songbook_service::index::int(ids[2])],
            )
            .await?;
            let titles = |v: Vec<songbook_service::youtube::Wanted>| {
                v.into_iter().map(|w| w.title).collect::<Vec<_>>()
            };
            assert_eq!(
                titles(songs_to_look_up(db, "", false).await?),
                vec!["Four", "Five"]
            );
            assert_eq!(
                titles(songs_to_look_up(db, "", true).await?),
                vec!["Two", "Four", "Five"]
            );
            db.execute(
                "UPDATE artists SET listed_as = 'AZ' WHERE deezer_id = 2",
                &[],
            )
            .await?;
            assert_eq!(
                titles(songs_to_look_up(db, "AZ", false).await?),
                vec!["Five"]
            );
            let _ = other;
            Ok(())
        })
        .await
        .unwrap();
}

fn names(artists: &[&str]) -> Vec<String> {
    artists.iter().map(ToString::to_string).collect()
}

fn video(id: &str, title: &str, channel: &str, duration: i64) -> quench_serde::Value {
    parse(&format!(
        r#"{{"id": "{id}", "title": "{title}", "channel": "{channel}", "duration": {duration}}}"#
    ))
}

#[quench_test::test]
fn a_video_title_holds_the_song_title_whatever_its_spelling() {
    for (title, seen) in [
        (
            "N.Y. State of Mind",
            "Nas - NY State Of Mind (Official Audio)",
        ),
        ("Pięć", "PIEC [prod. X]"),
        ("Not Like Me (Album Version Explicit)", "Not Like Me"),
        ("Intro (Trebol Clan es Trebol Clan)", "Trebol Clan - Intro"),
        ("Mother & Child - 2011 Remaster", "Mother and Child"),
        ("Song feat. Somebody", "Artist - Song"),
        ("Stay (Eminem Remix)", "Stay Rmx"),
        ("Abayarde (En Vivo)", "Abayarde (Live)"),
        ("A$AP Forever", "ASAP Forever"),
        ("Part 2", "Pt. 2"),
        ("(Intro)", "Intro"),
        ("Cypher - Live Version", "Cypher (Live)"),
    ] {
        assert!(matches(title, seen), "{title} / {seen}");
    }
    for (title, seen) in [
        ("Uprising", "Some Other Song"),
        ("One", "Someone Like You"),
        ("Stay (Remix)", "Artist - Stay"),
        ("Stay (Live at Wembley)", "Artist - Stay (Official Video)"),
        ("Stay - Instrumental", "Stay"),
        ("The Way", "The Other Way"),
    ] {
        assert!(!matches(title, seen), "{title} / {seen}");
    }
}

#[quench_test::test]
fn an_artist_is_named_by_the_video_title_or_the_channel() {
    assert!(names_artist("Nas", "Nas - Memory Lane", "some uploads"));
    assert!(names_artist("Nas", "Memory Lane", "NasVEVO"));
    assert!(names_artist("Nas", "Memory Lane", "Nas - Topic"));
    assert!(!names_artist("Nas", "Nasty Girl", "Nasty Records"));
    assert!(names_artist(
        "The Notorious B.I.G.",
        "Juicy",
        "Notorious BIG"
    ));
    assert!(names_artist("Słoń", "Slon - Czern", "x"));
    assert!(names_artist("Snoop Dogg", "Gin", "SnoopDoggTV"));
    assert!(!names_artist("Snoop Dogg", "Gin", "Some Fan"));
}

#[quench_test::test]
fn a_video_without_the_song_title_or_an_artist_is_never_taken() {
    let artists = names(&["Nas", "AZ"]);
    // The artist's own channel and the right length, but another song: refused.
    let other = video("a", "Halftime", "Nas - Topic", 240);
    let (_, accepted) = best_of(
        std::slice::from_ref(&other),
        &artists,
        "Memory Lane",
        Some(240),
    )
    .unwrap();
    assert!(!accepted);
    // The right title and length by somebody else: refused.
    let stranger = video("b", "Memory Lane", "Other Band - Topic", 240);
    let (_, accepted) = best_of(
        std::slice::from_ref(&stranger),
        &artists,
        "Memory Lane",
        Some(240),
    )
    .unwrap();
    assert!(!accepted);
    // A guest's channel will do, and it goes before better-scored videos that do not fit.
    let guest = video("c", "Memory Lane", "AZ - Topic", 240);
    let (best, accepted) = best_of(
        &[other, stranger, guest],
        &artists,
        "Memory Lane",
        Some(240),
    )
    .unwrap();
    assert!(accepted);
    assert_eq!(best.url, "https://www.youtube.com/watch?v=c");
}

#[quench_test::test]
fn youtube_music_results_are_looked_at_when_their_title_fits_and_they_are_new() {
    let results: Vec<_> = [
        ("a", "Memory Lane"),
        ("b", "Halftime"),
        ("c", "Memory Lane (Sittin' in da Park)"),
        ("d", "Memory Lane"),
        ("e", "Memory Lane"),
        ("f", "Memory Lane"),
    ]
    .iter()
    .map(|(id, title)| parse(&format!(r#"{{"id": "{id}", "title": "{title}"}}"#)))
    .collect();
    let known = [parse(r#"{"id": "a"}"#)];
    assert_eq!(
        music_picks(&results, "Memory Lane", &known),
        vec!["c", "d", "e"]
    );
}
