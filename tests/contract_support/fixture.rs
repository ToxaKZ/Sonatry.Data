use sonatry_data::{DataRepository, models::*};

pub struct Fixture {
    pub session_id: String,
    pub tracks: Vec<Track>,
    pub segments: Vec<Segment>,
}

impl Fixture {
    pub async fn seed(repository: &dyn DataRepository) -> Self {
        let session_id = uuid::Uuid::new_v4().to_string();
        let foreign_id = uuid::Uuid::new_v4().to_string();
        let mut tracks = Vec::new();
        for id in [&session_id, &foreign_id] {
            repository
                .put_session(
                    Session {
                        id: id.clone(),
                        title: "Contract fixture".into(),
                        state: "completed".into(),
                        created_at: String::new(),
                        finished_at: None,
                        metadata: serde_json::Value::Null,
                        revision: 0,
                    },
                    Some(0),
                )
                .await
                .unwrap();
            for track_id in ["audio", "imported"] {
                tracks.push(
                    repository
                        .put_track(Track {
                            session_id: id.clone(),
                            id: track_id.into(),
                            label: "Contract fixture".into(),
                            sample_rate: 48000,
                            channels: 2,
                            metadata: serde_json::Value::Null,
                        })
                        .await
                        .unwrap(),
                );
            }
        }
        let segments = [
            (&session_id, 0, "Обсудили проект сегодня"),
            (&session_id, 1_000_000, "Проверили проект сегодня"),
            (&foreign_id, 0, "Обсудили проект сегодня"),
        ]
        .into_iter()
        .map(|(id, start, text)| Segment {
            segment_id: uuid::Uuid::new_v4().to_string(),
            session_id: id.clone(),
            track_id: "audio".into(),
            start_us: start,
            end_us: start + 1_000_000,
            text: text.into(),
            language: "ru".into(),
            speaker_id: None,
            revision: 1,
            is_final: true,
        })
        .collect::<Vec<_>>();
        repository
            .commit(WriteBatch {
                segments: segments
                    .iter()
                    .map(|segment| SegmentWrite {
                        segment: segment.clone(),
                        expected_revision: 0,
                    })
                    .collect(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            repository.session(&session_id).await.unwrap().id,
            session_id
        );
        Self {
            session_id,
            tracks,
            segments,
        }
    }
}
