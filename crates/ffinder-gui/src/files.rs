//! A virtual table over a single published generation. Retain the visible
//! page and its neighbours, never a copy of the complete index.
use super::search_view::count_text;
use super::*;
use ffinder_ipc::FILE_PAGE_SIZE;

/// Load the next page this many rows early, so scrolling rarely waits. Less
/// than a page, or loading one end would discard rows needed at the other.
const PREFETCH_ROWS: usize = 50;

#[derive(Default)]
pub(super) struct Files {
    pub start: usize,
    pub total: usize,
    pub scanning: bool,
    pub preview: bool,
    pub first_visible: Option<usize>,
    pub missing: Option<usize>,
}

impl FFinderGuiState {
    pub(super) fn receive_files(
        &mut self,
        generation: SnapshotGeneration,
        rows: Vec<ffinder_query_engine::SearchResultRow>,
        total: usize,
        scanning: bool,
        preview: bool,
    ) {
        let start = self.request_offset;
        // A refresh can shrink the list past the current scroll position.
        // Return to the top instead of leaving an empty nonzero page.
        if start > 0 && rows.is_empty() && total > 0 {
            self.clear_results();
            self.search_issue = None;
            return;
        }
        if !preview
            && self.result_generation == Some(generation)
            && let Some(old) = &mut self.files
            && !old.preview
            && old.total == total
            && start >= old.start
            && start + rows.len() <= old.start + self.search_results.len()
        {
            old.scanning = scanning;
            return;
        }
        let selected = self.selected_result_path().map(str::to_owned);
        let mut incoming: Vec<_> = rows.iter().map(row_to_gui_result).collect();
        let mut window = Files {
            start,
            total,
            scanning,
            preview,
            ..Default::default()
        };
        if let Some(old) = self.files.as_ref()
            && !preview
            && !old.preview
            && self.result_generation == Some(generation)
            && total == old.total
        {
            if start == old.start + self.search_results.len() {
                window.start = old.start;
                self.search_results.append(&mut incoming);
                incoming = std::mem::take(&mut self.search_results);
                let remove = incoming.len().saturating_sub(FILE_PAGE_SIZE * 3);
                incoming.drain(..remove);
                window.start += remove;
            } else if start + incoming.len() == old.start {
                incoming.append(&mut self.search_results);
                incoming.truncate(FILE_PAGE_SIZE * 3);
            }
        }
        self.selected_result =
            selected.and_then(|path| incoming.iter().position(|row| row.path == path));
        self.search_results = incoming;
        self.files = Some(window);
        self.result_generation = Some(generation);
        self.next_offset = None;
        self.search_issue = None;
    }

    pub(super) fn table_len(&self) -> usize {
        self.files
            .as_ref()
            .filter(|w| !w.preview)
            .map_or(self.search_results.len(), |w| w.total)
    }

    pub(super) fn table_selection(&self) -> Option<usize> {
        self.selected_result
            .map(|i| self.files.as_ref().map_or(i, |w| w.start + i))
    }

    /// Called only for rows that the virtual table actually renders.
    pub(super) fn visible_row(&mut self, absolute: usize) -> Option<usize> {
        let Some(window) = self.files.as_mut() else {
            return Some(absolute);
        };
        window.first_visible.get_or_insert(absolute);
        let end = window.start + self.search_results.len();
        if !window.preview && window.missing.is_none() {
            if absolute < window.start {
                window.missing = Some(if window.start - absolute <= FILE_PAGE_SIZE {
                    window.start.saturating_sub(FILE_PAGE_SIZE)
                } else {
                    absolute / FILE_PAGE_SIZE * FILE_PAGE_SIZE
                });
            } else if absolute >= end && absolute < window.total {
                window.missing = Some(if absolute - end < FILE_PAGE_SIZE {
                    end
                } else {
                    absolute / FILE_PAGE_SIZE * FILE_PAGE_SIZE
                });
            } else if absolute + PREFETCH_ROWS >= end && end < window.total {
                window.missing = Some(end);
            } else if window.start > 0 && absolute < window.start + PREFETCH_ROWS {
                window.missing = Some(window.start.saturating_sub(FILE_PAGE_SIZE));
            }
        }
        (window.start..end)
            .contains(&absolute)
            .then(|| absolute - window.start)
    }

    pub(super) fn browser_label(&self, window: &Files) -> String {
        let count = window.total;
        let noun = if count == 1 { "file" } else { "files" };
        let activity = if window.preview {
            "Found so far"
        } else if window.scanning {
            "Indexing"
        } else {
            "All files"
        };
        let position = self
            .table_selection()
            .map_or_else(String::new, |i| format!("{} of ", count_text(i + 1)));
        let mut label = format!("{activity}  ·  {position}{} {noun}", count_text(count));
        if window.preview && count > self.search_results.len() {
            label.push_str(&format!(
                "  ·  Previewing first {}",
                self.search_results.len()
            ));
        }
        // Files arrive in path order until the first index is complete.
        if window.preview && self.sort.is_some() {
            label.push_str("  ·  Sorted after indexing");
        }
        label
    }
}

impl FFinderGuiApp {
    /// Empty queries use the same cancellable worker as live searches.
    pub(super) fn refresh_files(&mut self, ctx: &egui::Context) {
        if self.state.folder_roots.is_empty() && self.state.volumes.is_empty() {
            if self.state.files.is_some() {
                self.state.clear_results();
            }
            return;
        }
        let Some(window) = &self.state.files else {
            self.last_file_request = ctx.input(|i| i.time);
            self.dispatch_search(0);
            ctx.request_repaint();
            return;
        };
        let now = ctx.input(|i| i.time);
        let offset = if let Some(offset) = window.missing {
            offset
        } else {
            // The first request can arrive before the first scanner starts.
            // No published generation will change until that scan finishes.
            let waiting_for_files = window.total == 0;
            let interval = if window.scanning || waiting_for_files {
                0.75
            } else {
                3.0
            };
            let remaining = self.last_file_request + interval - now;
            let newer = self
                .state
                .status
                .as_ref()
                .and_then(|s| s.generation)
                .zip(self.state.result_generation)
                .is_some_and(|(current, shown)| current > shown);
            if remaining > 0.0 && !newer {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
                return;
            }
            if !newer && !window.scanning && !waiting_for_files && !self.control_pending {
                self.refresh_status();
                ctx.request_repaint();
                self.last_file_request = now;
                return;
            }
            self.visible_file_offset()
        };
        self.last_file_request = now;
        self.dispatch_search(offset);
        ctx.request_repaint();
    }

    pub(super) fn visible_file_offset(&self) -> usize {
        self.state
            .files
            .as_ref()
            .and_then(|w| w.first_visible)
            .unwrap_or_default()
            / FILE_PAGE_SIZE
            * FILE_PAGE_SIZE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffinder_core_model::ItemId;
    use ffinder_query_engine::SearchResultRow;

    fn page(offset: usize, total: usize, generation: u64) -> IpcResponse {
        let rows = (offset..total.min(offset + 100))
            .map(|i| SearchResultRow::new(ItemId::new(i as u64), format!("C:/files/{i:05}.txt")))
            .collect();
        IpcResponse::FilePage {
            generation: SnapshotGeneration::new(generation),
            rows,
            total,
            scanning: false,
            preview: false,
        }
    }
    fn receive(state: &mut FFinderGuiState, offset: usize, total: usize, generation: u64) {
        let request = state.prepare_search(offset);
        assert!(request.query.is_empty());
        assert_eq!(request.page.limit, 100);
        state.apply_search_response(Ok(page(offset, total, generation)));
    }
    #[test]
    fn browse_window_is_bounded_and_never_mixes_generations() {
        let mut state = FFinderGuiState::new();
        state.set_sort(GuiSortColumn::Name, SortDirection::Descending);
        for offset in (0..1000).step_by(100) {
            receive(&mut state, offset, 1000, 1);
            assert!(state.search_results.len() <= 300);
            let index = state.visible_row(offset).unwrap();
            assert_eq!(state.search_results[index].name, format!("{offset:05}.txt"));
        }
        assert_eq!(state.visible_row(699), None);
        assert_eq!(state.files.as_ref().unwrap().missing, Some(600));
        receive(&mut state, 600, 1000, 1);
        assert_eq!(state.search_results.len(), 300);
        assert_eq!(state.visible_row(600), Some(0));
        state.select_result(10);
        receive(&mut state, 600, 1001, 2);
        assert_eq!(state.search_results.len(), 100);
        assert_eq!(state.table_selection(), Some(610));
        receive(&mut state, 600, 10, 3);
        assert!(state.files.is_none());
        assert!(state.selected_result_path().is_none());
        receive(&mut state, 0, 10, 3);
        state.set_search_text("report");
        assert!(state.files.is_none() && state.search_results.is_empty());
        assert_eq!(state.prepare_search(0).page.limit, DEFAULT_PAGE_LIMIT);
    }

    fn browser() -> (
        FFinderGuiApp,
        std::sync::mpsc::Receiver<Job>,
        std::sync::mpsc::Sender<(IpcRequest, ServiceReply)>,
    ) {
        let mut state = FFinderGuiState::new();
        state.connection_state = ConnectionState::Connected;
        state
            .folder_roots
            .push(FolderRootStatus::stale("files", "C:/files", "ready"));
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("unused"),
            },
            state,
        );
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let (send, jobs) = std::sync::mpsc::sync_channel(2);
        let (reply, replies) = std::sync::mpsc::channel();
        app.search = BackgroundClient {
            requests: send,
            replies,
        };
        (app, jobs, reply)
    }

    #[test]
    fn typed_pages_keep_selection_and_restart_on_concurrent_publication() {
        let (mut app, jobs, reply) = browser();
        let ctx = egui::Context::default();
        let frame = |app: &mut FFinderGuiApp| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 620.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.render_frame(ctx),
            );
        };
        let results = |offset: usize, count: usize, generation| IpcResponse::Search {
            generation: SnapshotGeneration::new(generation),
            rows: (offset..offset + count)
                .map(|i| {
                    SearchResultRow::new(ItemId::new(i as u64), format!("C:/files/{i:05}.txt"))
                })
                .collect(),
            next_offset: Some(offset + count),
            corrected: None,
        };
        app.state.set_search_text("files");
        app.submit_search(0);
        let mut offset = 0;
        while offset < 3_000 {
            let job = jobs.try_recv().expect("requested continuation");
            let IpcRequest::Search(request) = &job.request else {
                panic!("expected search")
            };
            assert_eq!(request.page.offset, offset);
            // Long paths can shorten a pipe response.
            let count = request.page.limit.min(137);
            reply
                .send((job.request, Ok(results(offset, count, 1))))
                .unwrap();
            frame(&mut app);
            if offset == 0 {
                app.state.select_result(17);
            }
            offset += count;
            assert_eq!(app.state.table_len(), offset);
            assert_eq!(app.state.selected_result_path(), Some("C:/files/00017.txt"));
            app.load_more(offset - 1);
        }
        assert_eq!(app.state.search_results[2333].name, "02333.txt");
        let old_page = jobs.try_recv().unwrap().request;
        reply.send((old_page, Ok(results(offset, 10, 2)))).unwrap();
        frame(&mut app);
        assert!(app.state.search_results.is_empty());
        assert_eq!(app.state.selected_result_path(), None);
        let restart = jobs.try_recv().expect("refresh the new generation");
        assert!(matches!(&restart.request, IpcRequest::Search(r) if r.page.offset == 0));
        // A superseded request cannot append to the replacement list.
        app.cancel_active_search();
        app.state.set_search_text("changed");
        app.submit_search(0);
        reply
            .send((restart.request, Ok(results(0, 50, 2))))
            .unwrap();
        frame(&mut app);
        assert!(app.state.search_results.is_empty());
        assert!(
            matches!(jobs.try_recv().unwrap().request, IpcRequest::Search(r) if r.query == "changed")
        );
    }

    #[test]
    fn first_scan_refreshes_without_a_generation_change_and_typing_replaces_it() {
        let (mut app, jobs, reply) = browser();
        let ctx = egui::Context::default();
        let frame = |app: &mut FFinderGuiApp, t: f64| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 720.0),
                    )),
                    time: Some(t),
                    ..Default::default()
                },
                |ctx| app.render_frame(ctx),
            );
        };
        frame(&mut app, 0.0);
        let first = jobs.try_recv().unwrap();
        reply.send((first.request, Ok(page(0, 0, 1)))).unwrap();
        frame(&mut app, 0.8);
        let second = jobs.try_recv().unwrap();
        let mut live = page(0, 140, 1);
        if let IpcResponse::FilePage {
            preview, scanning, ..
        } = &mut live
        {
            *preview = true;
            *scanning = true;
        }
        reply.send((second.request, Ok(live))).unwrap();
        frame(&mut app, 0.9);
        assert_eq!(app.state.table_len(), 100);
        assert_eq!(app.state.files.as_ref().unwrap().total, 140);
        frame(&mut app, 1.6);
        let third = jobs.try_recv().unwrap();
        reply.send((third.request, Ok(page(0, 255, 2)))).unwrap();
        frame(&mut app, 1.7);
        assert_eq!(app.state.table_len(), 255);
        assert_eq!(app.state.search_results.len(), 100);
        app.state.set_search_text("report");
        frame(&mut app, 1.8);
        assert!(jobs.try_recv().is_err());
        app.state.set_search_text("");
        frame(&mut app, 1.9);
        assert!(
            matches!(jobs.try_recv().unwrap().request,IpcRequest::Search(r) if r.query.is_empty() && r.page.offset==0)
        );
    }

    #[test]
    fn empty_field_requests_one_page_then_scroll_fetches_more_in_both_layouts() {
        for width in [650.0, 1200.0] {
            let (mut app, jobs, reply) = browser();
            let ctx = egui::Context::default();
            let frame = |app: &mut FFinderGuiApp, t: f64, scroll: f32| {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 720.0),
                    )),
                    time: Some(t),
                    ..Default::default()
                };
                input
                    .events
                    .push(egui::Event::PointerMoved(egui::pos2(300.0, 450.0)));
                if scroll != 0.0 {
                    input.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, scroll),
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| app.render_frame(ctx));
            };
            frame(&mut app, 0.0, 0.0);
            let first = jobs.try_recv().unwrap().request;
            assert!(
                matches!(&first,IpcRequest::Search(r) if r.page.offset==0 && r.page.limit==100 && r.query.is_empty())
            );
            reply.send((first, Ok(page(0, 250, 1)))).unwrap();
            frame(&mut app, 0.1, 0.0);
            frame(&mut app, 0.2, 0.0);
            assert!(jobs.try_recv().is_err());
            assert_eq!(app.state.search_results.len(), 100);
            let mut requested = false;
            for step in 0..110 {
                frame(&mut app, 0.3 + step as f64 / 60.0, -100.0);
                if let Ok(job) = jobs.try_recv() {
                    assert!(
                        matches!(&job.request,IpcRequest::Search(r) if r.page.offset==100 && r.page.limit==100)
                    );
                    reply.send((job.request, Ok(page(100, 250, 1)))).unwrap();
                    requested = true;
                    break;
                }
            }
            assert!(requested, "no second page at width {width}");
            frame(&mut app, 2.5, 0.0);
            assert_eq!(app.state.search_results.len(), 200);
            assert_eq!(app.state.search_results[100].name, "00100.txt");
        }
    }
}
