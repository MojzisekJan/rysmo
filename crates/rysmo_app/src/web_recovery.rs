//! Reopening the documents an earlier browser visit stored. It makes no browser calls of
//! its own, so native tests cover it.
use rysmo_model::Editor;

use crate::{documents, files, state::App3d};

/// One stored document.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stored {
    pub id: f64,
    pub name: String,
    pub text: String,
    pub dirty: bool,
    /// Names the file handle that waits on the JavaScript side.
    pub token: f64,
    /// Could not be reopened by an earlier visit.
    pub aside: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Recovery {
    /// File tokens with the tab that took the document, or `None` when it stays closed.
    pub files: Vec<(f64, Option<u64>)>,
    /// Documents that could not be reopened. The next stored workspace must hold them,
    /// because it replaces the one they came from.
    pub aside: Vec<Stored>,
    pub message: Option<String>,
    /// Tabs were added behind the document the user works on.
    pub background: bool,
    /// Something went wrong, so `message` must not be replaced by a report of success.
    pub failed: bool,
}

/// Reopens the stored workspace. Without `restore` the user already works on something
/// else: that document stays in front and only unsaved models come back, as background
/// tabs.
pub(crate) fn reopen(app: &mut App3d, stored: Vec<Stored>, active: f64, restore: bool) -> Recovery {
    let mut recovery = Recovery::default();
    let mut errors = Vec::new();
    let mut chosen = None;
    let mut complete = false;
    // What an earlier visit set aside must not take the front or a tab from the rest.
    let (aside, documents): (Vec<_>, Vec<_>) = stored.into_iter().partition(|document| document.aside);
    for mut document in documents.into_iter().chain(aside) {
        let in_front = restore && !document.aside;
        if !in_front && !document.dirty {
            recovery.files.push((document.token, None));
            continue;
        }
        let opened = if in_front {
            files::open_text(app, &document.text, &document.name).map(|_| {
                if document.dirty {
                    app.editor.mark_dirty();
                }
                complete = true;
                app.documents.active
            })
        } else {
            open_background(app, &document).inspect(|_| recovery.background = true)
        };
        match opened {
            Ok(id) => {
                if in_front && document.id == active {
                    chosen = Some(id);
                }
                recovery.files.push((document.token, Some(id)));
            }
            Err(error) => {
                if !document.aside {
                    errors.push(error);
                }
                // A model that cannot be read is worth keeping whether it was saved or not.
                document.aside = true;
                document.dirty = true;
                recovery.aside.push(document);
            }
        }
    }
    if let Some(id) = chosen {
        documents::switch(app, id);
    }
    recovery.failed = !errors.is_empty();
    if recovery.failed {
        errors.push("The browser keeps what could not be reopened and tries again on the next visit.".into());
    }
    if complete {
        errors.insert(0, "Restored document workspace from the last visit.".into());
    } else if recovery.background {
        errors.insert(0, "Recovered unsaved models from the last visit. They are open in tabs.".into());
    }
    if !errors.is_empty() {
        recovery.message = Some(errors.join(" "));
    }
    recovery
}

fn open_background(app: &mut App3d, document: &Stored) -> Result<u64, String> {
    if app.documents.full() {
        return Err(format!("Cannot reopen {}: too many models are open.", document.name));
    }
    let model = rysmo_io::load(&document.text).map_err(|error| format!("Cannot open {}: {error}", document.name))?;
    let mut camera = model.camera.unwrap_or_default();
    if model.camera.is_none()
        && let Some((low, high)) = model.definition_bounds(None)
    {
        camera.frame(low, high);
    }
    let mut session = App3d::new(Editor::with_document(model));
    session.camera = camera;
    session.path = (document.name != "Untitled.rysmo").then(|| document.name.clone().into());
    session.editor.mark_dirty();
    let id = session.documents.active;
    app.documents.insert_background(session);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rysmo_math::DVec3;
    use rysmo_model::Command;

    fn line(length: f64) -> Command {
        Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X * length]], facing: None }
    }

    fn stored(id: f64, name: &str, length: f64, dirty: bool) -> Stored {
        let mut editor = Editor::new();
        editor.apply(line(length)).unwrap();
        let text = rysmo_io::save(editor.doc());
        Stored { id, name: name.into(), text, dirty, token: id + 100., aside: false }
    }

    fn lengths(app: &App3d) -> Vec<(f64, bool)> {
        let mut found: Vec<_> = app
            .documents
            .sessions(app)
            .map(|(_, session)| {
                let edge = session.editor.mesh().edges().next().unwrap().0;
                let (a, b) = session.editor.mesh().edge_points(edge);
                (a.distance(b), session.editor.is_dirty())
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }

    fn working() -> App3d {
        let mut app = App3d::new(Editor::new());
        app.editor.apply(line(1.)).unwrap();
        app
    }

    #[test]
    fn a_workspace_is_restored_with_its_active_tab() {
        let mut app = App3d::new(Editor::new());
        let documents = vec![stored(7., "house.rysmo", 2., true), stored(8., "shed.rysmo", 3., false)];
        let recovery = reopen(&mut app, documents, 7., true);
        assert_eq!(lengths(&app), [(2., true), (3., false)]);
        assert_eq!(app.path.as_deref(), Some("house.rysmo".as_ref()));
        assert_eq!(recovery.files[0], (107., Some(app.documents.active)));
        assert!(recovery.aside.is_empty() && !recovery.background);
        assert_eq!(recovery.message.as_deref(), Some("Restored document workspace from the last visit."));
    }

    #[test]
    fn unsaved_models_open_behind_work_that_started_before_the_restore() {
        let mut app = working();
        let front = app.documents.active;
        let documents = vec![
            stored(7., "house.rysmo", 2., true),
            stored(8., "shed.rysmo", 3., false),
            stored(9., "Untitled.rysmo", 4., true),
        ];
        let recovery = reopen(&mut app, documents, 7., false);
        assert_eq!(app.documents.active, front);
        assert_eq!(lengths(&app), [(1., true), (2., true), (4., true)]);
        assert!(recovery.background);
        assert!(recovery.message.unwrap().contains("open in tabs"));
        // The saved model stays closed and each recovered one keeps its own file.
        assert_eq!(recovery.files[1], (108., None));
        let house = recovery.files[0].1.unwrap();
        assert_ne!(house, front);
        documents::switch(&mut app, house);
        assert_eq!(app.path.as_deref(), Some("house.rysmo".as_ref()));
        let untitled = recovery.files[2].1.unwrap();
        documents::switch(&mut app, untitled);
        assert_eq!(app.path, None);
    }

    #[test]
    fn unreadable_models_are_set_aside_until_they_can_be_read() {
        for restore in [true, false] {
            let mut app = if restore { App3d::new(Editor::new()) } else { working() };
            let good = stored(8., "shed.rysmo", 3., true);
            let bad = Stored { text: "{".into(), ..stored(7., "house.rysmo", 2., true) };
            let recovery = reopen(&mut app, vec![bad.clone(), good], 7., restore);
            assert!(lengths(&app).contains(&(3., true)));
            assert_eq!(recovery.aside, [Stored { aside: true, ..bad }]);
            assert!(recovery.failed);
            let message = recovery.message.unwrap();
            assert!(message.contains("Cannot open house.rysmo") && message.contains("next visit"), "{message}");

            // A later visit stays quiet about it, then opens it once it can.
            let mut next = App3d::new(Editor::new());
            let mut kept = recovery.aside;
            let again = reopen(&mut next, kept.clone(), 0., true);
            assert_eq!((again.message, &again.aside), (None, &kept));
            kept[0].text = stored(7., "house.rysmo", 2., true).text;
            let mut next = working();
            let opened = reopen(&mut next, kept, 0., true);
            assert!(opened.aside.is_empty() && opened.background);
            assert_eq!(lengths(&next), [(1., true), (2., true)]);
        }
    }

    #[test]
    fn models_over_the_tab_limit_are_set_aside() {
        let mut app = working();
        let documents = (0..16).map(|k| stored(f64::from(k), "house.rysmo", 2., true)).collect();
        let recovery = reopen(&mut app, documents, 0., false);
        assert!(app.documents.full());
        assert_eq!((recovery.files.len(), recovery.aside.len()), (15, 1));
        assert!(recovery.message.unwrap().contains("too many models are open"));
    }
}
