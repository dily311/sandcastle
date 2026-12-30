use super::*;
use crate::{
    ipc::pages_contract::ListSortV1,
    outline::{self, numbers, outline, pictures},
    pages::{self, library, people, stories},
};

/// Me reads a story with Yuna. Minji is in no scene of it.
async fn told() -> Env {
    let env = Env::new(None).await;
    env.sql(
        "UPDATE person SET name='나',kind='persona' WHERE id='m'; UPDATE story SET persona_id='m';
         INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('n','민지','character',0,0);
         INSERT INTO story_cast VALUES('s','y',0),('s','m',0);
         INSERT INTO event(story_id,seq,uid,origin_uid,at_ms,real_at_ms,channel,kind,actor_name,body,meta_json) VALUES
          ('s',1,'1','1',10,0,'scene','assistant','Yuna','첫 말','{\"attachments\":[\"aa\",\"bb\"]}'),
          ('s',2,'2','2',20,0,'scene','variables',NULL,'x','{}'),
          ('s',3,'3','3',30,0,'scene','assistant','Yuna','**다음 날** <b>아침</b>\n바다로 갔다','{}'),
          ('s',4,'4','4',40,0,'dm:n~y','user','민지','둘만의 바다','{}'),
          ('s',5,'5','5',50,0,'dm:m~y','user','Yuna','<sticker>바다</sticker> 안녕','{}'),
          ('s',6,'6','6',60,0,'notice:illustrations','illustration',NULL,'그림','{\"blobSha256\":\"cc\"}'),
          ('s',7,'7','7',70,0,'scene','chapter',NULL,'바다','{\"chapterAfterSeq\":1}'),
          ('s',8,'8','8',80,0,'scene','assistant','Yuna','<Item></Item>','{}');
         INSERT INTO event_audience SELECT 's',seq,'y' FROM event;
         INSERT INTO event_audience SELECT 's',seq,'m' FROM event WHERE seq<>4;
         INSERT INTO event_audience VALUES('s',4,'n');",
    )
    .await;
    env
}
async fn read<T: Send + 'static>(env: &Env, work: impl FnOnce(&s::StoryTransaction<'_>) -> s::Result<T> + Send + 'static) -> T {
    env.store.db.execute_read(work).await.unwrap()
}

#[tokio::test]
async fn the_contents_of_a_story_come_a_page_at_a_time() {
    let env = told().await;
    read(&env, |tx| {
        let ask = |limit, after| outline::Ask {
            limit,
            after,
            ..Default::default()
        };
        let all = outline(tx, "s", &ask(9, 0))?;
        let entries: Vec<_> = all.entries.iter().map(|e| (e.number, e.seq, e.channel.as_str(), e.words.as_str())).collect();
        assert_eq!(
            entries,
            [
                (1, 1, "scene", "첫 말"),
                (2, 3, "scene", "다음 날 아침 바다로 갔다"),
                (3, 5, "dm:m~y", "<sticker>바다</sticker> 안녕"),
                (4, 8, "scene", "Yuna")
            ],
            "books of the story have no number, and letters between others are not seen"
        );
        let chapters: Vec<_> = all.chapters.iter().map(|c| (c.seq, c.title.as_str(), c.first, c.entries)).collect();
        assert_eq!(
            chapters,
            [(0, "", 1, 1), (7, "바다", 2, 3)],
            "a chapter that was made later starts where it says"
        );
        assert_eq!((all.total, all.matched, all.next), (4, 4, None));

        let first = outline(tx, "s", &ask(3, 0))?;
        assert_eq!(first.next, Some(5));
        let rest = outline(tx, "s", &ask(3, 5))?;
        assert_eq!((rest.entries.len(), rest.entries[0].number, rest.next), (1, 4, None));
        assert_eq!(outline(tx, "s", &ask(0, 0))?.entries, [], "chapters and counts alone");
        let one = outline(tx, "s", &outline::Ask { chapter: Some(0), ..ask(9, 0) })?;
        assert_eq!((one.entries.len(), one.total), (1, 4));

        assert_eq!((numbers(tx, "s", 3)?, numbers(tx, "s", 5)?), ((4, 2), (4, 3)));
        Ok(())
    })
    .await;
    env.close().await;
}

#[tokio::test]
async fn the_contents_can_be_searched_and_narrowed_to_bookmarks() {
    let env = told().await;
    read(&env, |tx| {
        let ask = |query: &str| outline::Ask {
            limit: 9,
            query: query.into(),
            ..Default::default()
        };
        let seqs = |o: &outline::Outline| o.entries.iter().map(|e| e.seq).collect::<Vec<_>>();
        let sea = outline(tx, "s", &ask(" 바다"))?;
        assert_eq!((seqs(&sea), sea.matched, sea.total), (vec![3, 5], 2, 4));
        assert_eq!(sea.chapters.iter().map(|c| c.matched).collect::<Vec<_>>(), [0, 2]);
        let marked = outline::Ask {
            only: Some([1, 5].into()),
            hits: [1].into(),
            ..ask("바다")
        };
        assert_eq!(seqs(&outline(tx, "s", &marked)?), [1, 5], "the words of a bookmark count too");
        Ok(())
    })
    .await;
    env.close().await;
}

#[tokio::test]
async fn pictures_come_newest_first_with_their_chapter() {
    let env = told().await;
    read(&env, |tx| {
        let page = |before, limit| pictures(tx, "s", before, limit, None);
        let first = page(None, 1)?;
        assert_eq!(
            (first.shots[0].sha256.as_str(), first.shots[0].chapter, first.next, first.total),
            ("cc", 7, Some(6), 3)
        );
        let rest = page(Some(6), 1)?;
        assert_eq!(
            rest.shots.iter().map(|x| x.sha256.as_str()).collect::<Vec<_>>(),
            ["aa", "bb"],
            "those of one entry stay together"
        );
        assert_eq!((rest.next, rest.shots[0].chapter), (None, 0));
        Ok(())
    })
    .await;
    env.close().await;
}

fn sorted(sort: ListSortV1, descending: bool, limit: usize) -> pages::Ask {
    pages::Ask {
        query: String::new(),
        sort,
        descending,
        cursor: None,
        limit,
        korean: true,
    }
}
/// Every page of a list, one after another.
fn turned<T>(mut ask: pages::Ask, mut page: impl FnMut(&pages::Ask) -> s::Result<pages::Page<T>>, id: impl Fn(&T) -> String) -> Vec<String> {
    let mut seen = vec![];
    loop {
        let found = page(&ask).unwrap();
        assert!(found.items.len() <= ask.limit);
        seen.extend(found.items.iter().map(&id));
        match found.next {
            Some(next) => ask.cursor = Some(next),
            None => return seen,
        }
    }
}

#[tokio::test]
async fn pages_of_people_neither_skip_nor_repeat() {
    let env = Env::new(None).await;
    env.sql(
        "DELETE FROM person;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<25)
         INSERT INTO person(id,name,kind,created_at,updated_at) SELECT printf('p%02d',i),'같은 이름','character',i,i/10 FROM n;
         INSERT INTO person(id,name,kind,card_json,meta_json,created_at,updated_at) VALUES
          ('a','Zoe','character','{\"data\":{\"description\":\"**{{char}}**의 집\",\"tags\":[\"바다\"]}}','{\"favorite\":true}',0,0),
          ('b','가온','character','{\"description\":\"길다\",\"tags\":[\"바다\"]}','{\"tags\":[\"산\"],\"assets\":{\"avatarBlobSha256\":\"ff\"}}',0,0),
          ('me','나','persona','{}','{}',0,0);",
    )
    .await;
    read(&env, |tx| {
        let cards = pages::PeopleFilter {
            kind: Some("character".into()),
            ..Default::default()
        };
        for (sort, down) in [(ListSortV1::Recent, true), (ListSortV1::Name, false), (ListSortV1::Created, false)] {
            let mut ids = turned(sorted(sort, down, 4), |ask| people(tx, ask, &cards), |p| p.id.clone());
            assert_eq!(ids.len(), 27, "{sort:?}");
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 27, "{sort:?}");
        }
        let named = people(tx, &sorted(ListSortV1::Name, false, 99), &cards)?;
        assert_eq!(
            (named.items[0].name.as_str(), named.items[26].name.as_str()),
            ("가온", "Zoe"),
            "Hangul first in Korean"
        );
        assert_eq!(
            (named.items[26].intro.as_str(), named.items[0].avatar_blob_sha256.as_deref()),
            ("Zoe의 집", Some("ff"))
        );
        let find = |query: &str, filter: pages::PeopleFilter| {
            let page = people(
                tx,
                &pages::Ask {
                    query: query.into(),
                    ..sorted(ListSortV1::Name, false, 9)
                },
                &filter,
            )
            .unwrap();
            (page.items.into_iter().map(|p| p.id).collect::<Vec<_>>(), page.total, page.matched)
        };
        assert_eq!(find("zo", Default::default()), (vec!["a".into()], 28, 1));
        assert_eq!(find("바다", Default::default()).0, ["a"], "tags someone wrote replace those of the card");
        assert_eq!(
            find(
                "",
                pages::PeopleFilter {
                    tag: Some("산".into()),
                    ..Default::default()
                }
            )
            .0,
            ["b"]
        );
        assert_eq!(
            find(
                "",
                pages::PeopleFilter {
                    favorite: true,
                    ..Default::default()
                }
            )
            .0,
            ["a"]
        );
        Ok(())
    })
    .await;
    env.close().await;
}

#[tokio::test]
async fn stories_and_the_library_are_listed_without_their_contents() {
    let env = told().await;
    env.sql(
        "UPDATE story SET meta_json='{\"folder\":\"항구\",\"assets\":{\"backgroundBlobSha256\":\"dd\"}}',updated_at=1;
         INSERT INTO story(id,title,parent_id,fork_seq,fork_revision,meta_json,clock_at,created_at,updated_at) VALUES
          ('b','Branch','s',3,99,'{}',0,0,9),('c','Copy','s',3,99,'{\"copy\":true}',0,0,5),('daily-m','폰',NULL,NULL,NULL,'{\"daily\":true}',0,0,9),
          ('t','Pinned',NULL,NULL,NULL,'{\"pinned\":true}',0,0,0);
         INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at) VALUES
          ('l1','lorebook','항구','1','{\"entries\":{\"0\":{\"content\":\"등대\"},\"4\":{}}}','{}',0,0),('l2','lorebook','산','2','{\"entries\":[{}]}','{}',0,0),
          ('r','regex','정규식','3','[{},{},{}]','[]',0,0),('q','preset','프리셋','4','{\"prompts\":[{}]}','{}',0,0);",
    )
    .await;
    read(&env, |tx| {
        let recent = || sorted(ListSortV1::Recent, true, 9);
        let all = stories(tx, &recent(), &Default::default())?;
        assert_eq!(
            all.items.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["t", "c", "s"],
            "no branches and no phones"
        );
        let story = &all.items[2];
        assert_eq!(
            (story.branches, story.folder.as_deref(), story.cover_blob_sha256.as_deref()),
            (1, Some("항구"), Some("dd"))
        );
        assert_eq!(
            turned(
                sorted(ListSortV1::Recent, true, 1),
                |ask| stories(tx, ask, &Default::default()),
                |x| x.id.clone()
            ),
            ["t", "c", "s"]
        );
        let find = |query: &str, filter| {
            stories(
                tx,
                &pages::Ask {
                    query: query.into(),
                    ..recent()
                },
                &filter,
            )
            .unwrap()
            .items
            .len()
        };
        assert_eq!(
            (find("yuna", pages::StoryFilter::default()), find("항구", pages::StoryFilter::default())),
            (1, 1)
        );
        assert_eq!(
            find(
                "",
                pages::StoryFilter {
                    branched: true,
                    ..Default::default()
                }
            ),
            1
        );
        assert_eq!(
            find(
                "",
                pages::StoryFilter {
                    person_id: Some("y".into()),
                    ..Default::default()
                }
            ),
            1
        );

        let shelf = library(tx, &sorted(ListSortV1::Name, false, 9), &Default::default())?;
        let counts: Vec<_> = shelf.items.iter().map(|x| (x.id.as_str(), x.entries)).collect();
        assert_eq!(counts, [("l2", 1), ("r", 3), ("q", 1), ("l1", 2)]);
        let lit = library(
            tx,
            &pages::Ask {
                query: "등대".into(),
                ..recent()
            },
            &Default::default(),
        )?;
        assert_eq!((lit.items[0].id.as_str(), lit.matched, lit.total), ("l1", 1, 4), "books are looked through");
        Ok(())
    })
    .await;
    env.close().await;
}

/// cargo test -p sandcastle --release --lib lists::large -- --ignored --nocapture
#[tokio::test]
#[ignore = "measures lists of a large collection"]
async fn large_lists_are_quick() {
    let env = Env::new(None).await;
    scale::long_story(&env, 50_000, 40).await;
    env.sql(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
         INSERT INTO person(id,name,kind,card_json,created_at,updated_at)
         SELECT 'x'||i,'사람 '||i,'character',json_object('data',json_object('description',printf('%.*c',6000,'가'),'tags',json_array('t'||(i%20)))),i,i FROM n;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
         INSERT INTO story(id,title,clock_at,created_at,updated_at) SELECT 'x'||i,'이야기 '||i,0,i,i FROM n;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1000)
         INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at)
         SELECT 'x'||i,'lorebook','책 '||i,'x'||i,json_object('entries',json_array(printf('%.*c',20000,'가'))),'{}',i,i FROM n;",
    )
    .await;
    read(&env, |tx| {
        let clock = |what: &str, work: &dyn Fn() -> s::Result<()>| {
            let at = std::time::Instant::now();
            work().unwrap();
            println!("{what}: {} ms", at.elapsed().as_millis());
        };
        let recent = |query: &str| pages::Ask {
            query: query.into(),
            ..sorted(ListSortV1::Recent, true, 50)
        };
        clock("contents of 50,000", &|| {
            outline(
                tx,
                "s",
                &outline::Ask {
                    limit: 200,
                    ..Default::default()
                },
            )
            .map(drop)
        });
        clock("words in 50,000", &|| {
            outline(
                tx,
                "s",
                &outline::Ask {
                    limit: 200,
                    query: "안개".into(),
                    ..Default::default()
                },
            )
            .map(drop)
        });
        clock("number in 50,000", &|| numbers(tx, "s", 49_000).map(drop));
        clock("pictures in 50,000", &|| pictures(tx, "s", None, 200, None).map(drop));
        clock("5,000 people", &|| people(tx, &recent("사람 49"), &Default::default()).map(drop));
        clock("5,000 stories", &|| stories(tx, &recent(""), &Default::default()).map(drop));
        clock("1,000 books", &|| library(tx, &recent(""), &Default::default()).map(drop));
        clock("words in 1,000 books", &|| library(tx, &recent("등대"), &Default::default()).map(drop));
        Ok(())
    })
    .await;
    env.close().await;
}

#[tokio::test]
async fn chapter_after_seq_is_shared_by_outline_and_picture_sources() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            for seq in 1..=10 {
                tx.execute(
                    r#"INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json)
                VALUES('s',?1,'u'||?1,0,0,'scene','user','word','{"attachments":["direct"]}')"#,
                    [seq],
                )?;
            }
            tx.execute_batch(
                r#"INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json)
            VALUES('s',11,'marker',0,0,'scene','chapter','Later','{"chapterAfterSeq":5}')"#,
            )?;
            for (index, after) in ["5", "6", "0", "null", "-1", "99", "11", r#""bad""#].iter().enumerate() {
                let seq = 12 + index as i64;
                tx.execute(
                    "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json)
                VALUES('s',?1,'u'||?1,0,0,'notice:illustrations','illustration','prompt',?2)",
                    (seq, format!(r#"{{"afterSeq":{after},"blobSha256":"image"}}"#)),
                )?;
            }
            let all = outline(tx, "s", &Default::default())?;
            assert_eq!(all.chapters.iter().map(|c| (c.seq, c.entries)).collect::<Vec<_>>(), [(0, 5), (11, 5)]);
            for (chapter, seq, source) in [(0, 12, 5), (11, 13, 6)] {
                let page = pictures(tx, "s", None, 1, Some(chapter))?;
                assert_eq!(
                    (page.total, page.next, page.shots[0].source_seq, page.shots[0].source_chapter),
                    (6, Some(seq), Some(source), Some(chapter))
                );
            }
            tx.execute("UPDATE event SET deleted=1 WHERE seq=5", [])?;
            assert_eq!(pictures(tx, "s", None, 20, None)?.total, 10);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[test]
fn crossing_hidden_tags_cannot_expose_bookmark_notes() {
    for tag in ["recall", "updateVar", "bgm", "script", "style", "think"] {
        for space in [' ', '\x0c'] {
            let body = format!("<{tag}><note{space}key='k'></{tag}>PRIVATE_NOTE</note>public");
            assert_eq!(outline::plain(&body, 160), "public");
        }
    }
    assert_eq!(outline::plain("hello<NOTE\x0ckey='k'>secret", 160), "hello");
}
