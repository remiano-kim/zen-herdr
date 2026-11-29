use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Clear, Widget},
};

use super::render::{display_width, put_right_text, put_segment, put_text};
use super::*;
use crate::api::schema::AgentStatus;

pub(crate) const ZEN_HEADER_ROWS: u16 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ZenModeTab {
    #[default]
    Inbox,
    Dispatch,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ZenTarget {
    pub(crate) endpoint_id: ClientEndpointId,
    pub(crate) pane_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZenCardInfo {
    pub(crate) target: ZenTarget,
    pub(crate) endpoint_label: String,
    pub(crate) workspace_id: String,
    pub(crate) workspace_label: String,
    pub(crate) branch: Option<String>,
    pub(crate) tab_label: Option<String>,
    pub(crate) agent_label: String,
    pub(crate) title: Option<String>,
    pub(crate) status: AgentStatus,
    pub(crate) state_label: String,
    pub(crate) state_change_seq: u64,
    pub(crate) recency: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZenSelectionResult {
    pub(crate) active_card: Option<ZenCardInfo>,
    pub(crate) remaining_count: usize,
    pub(crate) locked_card_resolved: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ClientZenState {
    pub(crate) active: bool,
    pub(crate) tab: ZenModeTab,
    pub(crate) locked_target: Option<ZenTarget>,
    pub(crate) skipped_targets: Vec<ZenTarget>,
    pub(crate) dismissed_stamps: HashMap<ZenTarget, u64>,
    pub(crate) recent_acked_seq: HashMap<ZenTarget, u64>,
    pub(crate) ack_clock: u64,
    pub(crate) cleared_count: usize,
    pub(crate) peeking_target: Option<ZenTarget>,
    pub(crate) all_clear_selected: usize,
    pub(crate) dispatch_selected: usize,
    pub(crate) dispatch_assigning: Option<ZenTarget>,
}

pub(crate) fn select_zen_top_card(
    blocked: &[ZenCardInfo],
    done: &[ZenCardInfo],
    locked_target: Option<&ZenTarget>,
    skipped_targets: &[ZenTarget],
) -> ZenSelectionResult {
    let pool: Vec<&ZenCardInfo> = blocked.iter().chain(done.iter()).collect();
    if pool.is_empty() {
        return ZenSelectionResult {
            active_card: None,
            remaining_count: 0,
            locked_card_resolved: locked_target.is_some(),
        };
    }

    // 1. Sticky Lock: keep showing the locked card while it remains actionable
    if let Some(locked) = locked_target {
        if let Some(found) = pool.iter().find(|card| &card.target == locked) {
            return ZenSelectionResult {
                active_card: Some((*found).clone()),
                remaining_count: pool.len().saturating_sub(1),
                locked_card_resolved: false,
            };
        }
    }

    let locked_card_resolved = locked_target.is_some();

    // 2. Prefer non-skipped cards in priority order
    if let Some(unskipped) = pool
        .iter()
        .find(|card| !skipped_targets.contains(&card.target))
    {
        return ZenSelectionResult {
            active_card: Some((*unskipped).clone()),
            remaining_count: pool.len().saturating_sub(1),
            locked_card_resolved,
        };
    }

    // 3. All actionable cards were skipped -> pick the one skipped earliest
    for skipped in skipped_targets {
        if let Some(found) = pool.iter().find(|card| &card.target == skipped) {
            return ZenSelectionResult {
                active_card: Some((*found).clone()),
                remaining_count: pool.len().saturating_sub(1),
                locked_card_resolved,
            };
        }
    }

    ZenSelectionResult {
        active_card: Some(pool[0].clone()),
        remaining_count: pool.len().saturating_sub(1),
        locked_card_resolved,
    }
}

pub(crate) fn compute_next_skipped_order(
    pool: &[ZenCardInfo],
    current_target: &ZenTarget,
    prev_skipped: &[ZenTarget],
) -> (Option<ZenTarget>, Vec<ZenTarget>) {
    let valid_targets: Vec<ZenTarget> = pool.iter().map(|c| c.target.clone()).collect();
    if valid_targets.len() <= 1 {
        return (valid_targets.first().cloned(), Vec::new());
    }

    let mut updated: Vec<ZenTarget> = prev_skipped
        .iter()
        .filter(|t| valid_targets.contains(t) && *t != current_target)
        .cloned()
        .collect();
    updated.push(current_target.clone());

    if let Some(first_fresh) = valid_targets.iter().find(|t| !updated.contains(t)) {
        return (Some(first_fresh.clone()), updated);
    }

    let first_other = valid_targets
        .iter()
        .find(|t| *t != current_target)
        .or_else(|| valid_targets.first())
        .cloned();
    (first_other, vec![current_target.clone()])
}

pub(crate) fn build_dispatch_deck(
    idle_cards: &[ZenCardInfo],
    recent_acked_seq: &HashMap<ZenTarget, u64>,
) -> Vec<ZenCardInfo> {
    let mut deck = idle_cards.to_vec();
    deck.sort_by(|a, b| {
        let ack_a = recent_acked_seq.get(&a.target).copied().unwrap_or(0);
        let ack_b = recent_acked_seq.get(&b.target).copied().unwrap_or(0);
        ack_b
            .cmp(&ack_a)
            .then_with(|| b.recency.cmp(&a.recency))
            .then_with(|| a.workspace_label.cmp(&b.workspace_label))
    });
    deck
}

impl ClientShellState {
    pub(super) fn collect_zen_buckets(
        &self,
    ) -> (
        Vec<ZenCardInfo>,
        Vec<ZenCardInfo>,
        Vec<ZenCardInfo>,
        Vec<ZenCardInfo>,
    ) {
        let rows = super::aggregate_navigation::aggregate_agent_rows(
            &self.endpoints,
            &self.active_endpoint_id,
            crate::config::AgentPanelSortConfig::Priority,
        );
        let mut blocked = Vec::new();
        let mut done = Vec::new();
        let mut working = Vec::new();
        let mut idle = Vec::new();

        for row in rows {
            if row.endpoint.stale() {
                continue;
            }
            let snapshot = row.endpoint.snapshot;
            let agent = row.agent;
            let target = ZenTarget {
                endpoint_id: row.endpoint.endpoint_id.clone(),
                pane_id: agent.pane_id.clone(),
            };
            let workspace = snapshot
                .workspaces
                .iter()
                .find(|ws| ws.workspace_id == agent.workspace_id);
            let workspace_label = workspace
                .map(|ws| ws.label.clone())
                .unwrap_or_else(|| agent.workspace_id.clone());
            let branch = workspace.and_then(|ws| ws.branch.clone());
            let tab_label = snapshot
                .tabs
                .iter()
                .find(|tab| tab.tab_id == agent.tab_id)
                .map(|tab| tab.label.clone());
            let agent_label = agent
                .display_agent
                .as_deref()
                .or(agent.name.as_deref())
                .or(agent.agent.as_deref())
                .unwrap_or("agent")
                .to_owned();
            let title = agent
                .title
                .clone()
                .or_else(|| agent.terminal_title_stripped.clone())
                .or_else(|| agent.terminal_title.clone());
            let state_label = agent
                .state_labels
                .iter()
                .find(|(k, _)| k == status_text(agent.agent_status))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| status_text(agent.agent_status).to_owned());

            let dismissed_at = self.zen.dismissed_stamps.get(&target).copied();
            let is_dismissed = dismissed_at == Some(agent.state_change_seq);

            let card = ZenCardInfo {
                target,
                endpoint_label: row.endpoint.label.to_owned(),
                workspace_id: agent.workspace_id.clone(),
                workspace_label,
                branch,
                tab_label,
                agent_label,
                title,
                status: agent.agent_status,
                state_label,
                state_change_seq: agent.state_change_seq,
                recency: row.recency,
            };

            match agent.agent_status {
                AgentStatus::Blocked => {
                    if !is_dismissed {
                        blocked.push(card);
                    } else {
                        idle.push(card);
                    }
                }
                AgentStatus::Done => {
                    if !is_dismissed {
                        done.push(card);
                    } else {
                        idle.push(card);
                    }
                }
                AgentStatus::Working => working.push(card),
                AgentStatus::Idle | AgentStatus::Unknown => idle.push(card),
            }
        }

        (blocked, done, working, idle)
    }

    pub(super) fn zen_shows_terminal_surface(&self) -> bool {
        if !self.zen.active {
            return true;
        }
        self.zen_active_terminal_target().is_some()
    }

    pub(super) fn zen_active_terminal_target(&self) -> Option<ZenTarget> {
        if !self.zen.active {
            return None;
        }
        let (blocked, done, working, idle) = self.collect_zen_buckets();
        match self.zen.tab {
            ZenModeTab::Inbox => {
                let selection = select_zen_top_card(
                    &blocked,
                    &done,
                    self.zen.locked_target.as_ref(),
                    &self.zen.skipped_targets,
                );
                if let Some(card) = selection.active_card {
                    return Some(card.target);
                }
                if let Some(peek) = self.zen.peeking_target.as_ref() {
                    let exists = working.iter().chain(idle.iter()).any(|c| &c.target == peek);
                    if exists {
                        return Some(peek.clone());
                    }
                }
                None
            }
            ZenModeTab::Dispatch => {
                if let Some(assigning) = self.zen.dispatch_assigning.as_ref() {
                    let still_idle = idle
                        .iter()
                        .chain(blocked.iter())
                        .chain(done.iter())
                        .any(|c| &c.target == assigning);
                    if still_idle {
                        return Some(assigning.clone());
                    }
                }
                None
            }
        }
    }

    pub(super) fn reconcile_zen_state(&mut self, outcome: &mut ClientShellInput) {
        if !self.zen.active {
            return;
        }
        let (blocked, done, working, idle) = self.collect_zen_buckets();

        // Check if a dispatched agent in Dispatch mode started Working -> auto-return to Inbox!
        if self.zen.tab == ZenModeTab::Dispatch {
            if let Some(assigning) = self.zen.dispatch_assigning.clone() {
                if working.iter().any(|c| c.target == assigning) {
                    self.zen.ack_clock = self.zen.ack_clock.saturating_add(1);
                    self.zen
                        .recent_acked_seq
                        .insert(assigning, self.zen.ack_clock);
                    self.zen.dispatch_assigning = None;
                    self.zen.tab = ZenModeTab::Inbox;
                    outcome.repaint = true;
                } else if !idle
                    .iter()
                    .chain(blocked.iter())
                    .chain(done.iter())
                    .any(|c| c.target == assigning)
                {
                    self.zen.dispatch_assigning = None;
                    outcome.repaint = true;
                }
            }
        }

        // Reconcile Inbox sticky lock & automatic advance when locked card resolves
        let selection = select_zen_top_card(
            &blocked,
            &done,
            self.zen.locked_target.as_ref(),
            &self.zen.skipped_targets,
        );

        if selection.locked_card_resolved {
            if let Some(prev_locked) = self.zen.locked_target.take() {
                self.zen.ack_clock = self.zen.ack_clock.saturating_add(1);
                self.zen
                    .recent_acked_seq
                    .insert(prev_locked, self.zen.ack_clock);
                self.zen.cleared_count = self.zen.cleared_count.saturating_add(1);
            }
            outcome.repaint = true;
        }

        let next_locked = selection.active_card.as_ref().map(|c| c.target.clone());
        if next_locked.is_some() {
            // If an actionable card arrived while peeking in All Clear, exit peek to handle the actionable card
            self.zen.peeking_target = None;
        } else if let Some(peek) = self.zen.peeking_target.as_ref() {
            let exists = working.iter().chain(idle.iter()).any(|c| &c.target == peek);
            if !exists {
                self.zen.peeking_target = None;
                outcome.repaint = true;
            }
        }

        if self.zen.locked_target != next_locked {
            self.zen.locked_target = next_locked;
            outcome.repaint = true;
        }

        if !working.is_empty() {
            self.zen.all_clear_selected = self
                .zen
                .all_clear_selected
                .min(working.len().saturating_sub(1));
        } else {
            self.zen.all_clear_selected = 0;
        }

        let deck = build_dispatch_deck(&idle, &self.zen.recent_acked_seq);
        if !deck.is_empty() {
            self.zen.dispatch_selected =
                self.zen.dispatch_selected.min(deck.len().saturating_sub(1));
        } else {
            self.zen.dispatch_selected = 0;
        }

        // Ensure the active terminal target in Zen Mode is focused on the endpoint
        if let Some(target) = self.zen_active_terminal_target() {
            let already_focused = target.endpoint_id == self.active_endpoint_id
                && self
                    .snapshot
                    .as_deref()
                    .and_then(|s| s.focused_pane_id.as_deref())
                    == Some(target.pane_id.as_str());
            if !already_focused {
                self.focus_or_activate(
                    target.endpoint_id,
                    ClientEndpointFocusTarget::Pane(target.pane_id),
                    outcome,
                );
            }
        }
    }

    pub(super) fn toggle_zen_mode(&mut self, outcome: &mut ClientShellInput) {
        self.zen.active = !self.zen.active;
        if self.zen.active {
            self.zen.tab = ZenModeTab::Inbox;
            self.zen.peeking_target = None;
            self.zen.dispatch_assigning = None;
            self.mode = ClientShellMode::Terminal;
            self.reconcile_zen_state(outcome);
        } else {
            self.zen.locked_target = None;
            self.zen.peeking_target = None;
            self.zen.dispatch_assigning = None;
            if let Some(surface) = self.pane_surface.clone() {
                self.acknowledge_active_surface_agents(&surface);
            }
        }
        self.invalidate_pane_surface();
        outcome.repaint = true;
        outcome.resize = true;
    }

    pub(super) fn zen_ack_and_next(&mut self, outcome: &mut ClientShellInput) {
        if !self.zen.active {
            self.toggle_zen_mode(outcome);
            return;
        }
        if self.zen.tab != ZenModeTab::Inbox {
            self.zen.tab = ZenModeTab::Inbox;
            self.zen.dispatch_assigning = None;
            self.reconcile_zen_state(outcome);
            outcome.repaint = true;
            return;
        }

        let (blocked, done, _, _) = self.collect_zen_buckets();
        let selection = select_zen_top_card(
            &blocked,
            &done,
            self.zen.locked_target.as_ref(),
            &self.zen.skipped_targets,
        );
        let Some(active) = selection.active_card else {
            if self.zen.peeking_target.take().is_some() {
                outcome.repaint = true;
            }
            return;
        };

        // Mark this card's current state_change_seq acknowledged & stamped
        self.zen
            .dismissed_stamps
            .insert(active.target.clone(), active.state_change_seq);
        self.zen.ack_clock = self.zen.ack_clock.saturating_add(1);
        self.zen
            .recent_acked_seq
            .insert(active.target.clone(), self.zen.ack_clock);
        self.zen.cleared_count = self.zen.cleared_count.saturating_add(1);
        self.zen.skipped_targets.retain(|t| t != &active.target);

        if let Some(endpoint) = self
            .endpoints
            .iter_mut()
            .find(|e| e.endpoint_id == active.target.endpoint_id)
        {
            if let Some(snapshot) = endpoint.snapshot.as_deref_mut() {
                endpoint
                    .agent_presentation
                    .acknowledge_pane(snapshot, &active.target.pane_id);
            }
            if endpoint.endpoint_id == self.active_endpoint_id {
                self.snapshot = endpoint.snapshot.clone();
            }
        }

        self.zen.locked_target = None;
        self.reconcile_zen_state(outcome);
        outcome.repaint = true;
    }

    pub(super) fn zen_skip_current(&mut self, outcome: &mut ClientShellInput) {
        if !self.zen.active {
            return;
        }
        if self.zen.tab == ZenModeTab::Dispatch {
            let (_, _, _, idle) = self.collect_zen_buckets();
            let deck = build_dispatch_deck(&idle, &self.zen.recent_acked_seq);
            if !deck.is_empty() {
                self.zen.dispatch_selected = (self.zen.dispatch_selected + 1) % deck.len();
                if self.zen.dispatch_assigning.is_some() {
                    self.zen.dispatch_assigning =
                        Some(deck[self.zen.dispatch_selected].target.clone());
                }
                self.reconcile_zen_state(outcome);
                outcome.repaint = true;
            }
            return;
        }

        let (blocked, done, _, _) = self.collect_zen_buckets();
        let pool: Vec<ZenCardInfo> = blocked.iter().chain(done.iter()).cloned().collect();
        let selection = select_zen_top_card(
            &blocked,
            &done,
            self.zen.locked_target.as_ref(),
            &self.zen.skipped_targets,
        );
        let Some(active) = selection.active_card else {
            return;
        };
        let (next_target, next_skipped) =
            compute_next_skipped_order(&pool, &active.target, &self.zen.skipped_targets);
        self.zen.skipped_targets = next_skipped;
        self.zen.locked_target = next_target;
        self.reconcile_zen_state(outcome);
        outcome.repaint = true;
    }

    pub(super) fn zen_toggle_dispatch(&mut self, outcome: &mut ClientShellInput) {
        if !self.zen.active {
            self.zen.active = true;
            self.zen.tab = ZenModeTab::Dispatch;
            self.zen.peeking_target = None;
            self.zen.dispatch_assigning = None;
            self.mode = ClientShellMode::Terminal;
            self.reconcile_zen_state(outcome);
            self.invalidate_pane_surface();
            outcome.repaint = true;
            outcome.resize = true;
            return;
        }
        self.zen.tab = match self.zen.tab {
            ZenModeTab::Inbox => ZenModeTab::Dispatch,
            ZenModeTab::Dispatch => ZenModeTab::Inbox,
        };
        self.zen.peeking_target = None;
        self.zen.dispatch_assigning = None;
        self.reconcile_zen_state(outcome);
        outcome.repaint = true;
    }

    pub(super) fn handle_zen_stage_key(
        &mut self,
        key: &crate::input::TerminalKey,
        outcome: &mut ClientShellInput,
    ) -> bool {
        if !self.zen.active || self.overlay.is_some() || self.mode != ClientShellMode::Terminal {
            return false;
        }
        // Only intercept plain navigation keys when Zen Mode is displaying a board (All Clear or Dispatch Deck)
        // rather than an attached interactive terminal pane.
        if self.zen_shows_terminal_surface() {
            return false;
        }
        if !key.modifiers.difference(KeyModifiers::SHIFT).is_empty() {
            return false;
        }

        let (_, _, working, idle) = self.collect_zen_buckets();
        let deck = build_dispatch_deck(&idle, &self.zen.recent_acked_seq);

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if self.zen.tab == ZenModeTab::Dispatch {
                    self.zen.tab = ZenModeTab::Inbox;
                    outcome.repaint = true;
                } else {
                    self.toggle_zen_mode(outcome);
                }
                true
            }
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('d' | 'D') => {
                self.zen_toggle_dispatch(outcome);
                true
            }
            KeyCode::Char('n' | 'N') => {
                self.begin_worktree_action(crate::input::KeybindAction::NewWorktree, outcome);
                true
            }
            KeyCode::Up | KeyCode::Char('k') => {
                match self.zen.tab {
                    ZenModeTab::Inbox => {
                        if !working.is_empty() {
                            self.zen.all_clear_selected =
                                (self.zen.all_clear_selected + working.len() - 1) % working.len();
                            outcome.repaint = true;
                        }
                    }
                    ZenModeTab::Dispatch => {
                        if !deck.is_empty() {
                            self.zen.dispatch_selected =
                                (self.zen.dispatch_selected + deck.len() - 1) % deck.len();
                            outcome.repaint = true;
                        }
                    }
                }
                true
            }
            KeyCode::Down | KeyCode::Char('j') => {
                match self.zen.tab {
                    ZenModeTab::Inbox => {
                        if !working.is_empty() {
                            self.zen.all_clear_selected =
                                (self.zen.all_clear_selected + 1) % working.len();
                            outcome.repaint = true;
                        }
                    }
                    ZenModeTab::Dispatch => {
                        if !deck.is_empty() {
                            self.zen.dispatch_selected =
                                (self.zen.dispatch_selected + 1) % deck.len();
                            outcome.repaint = true;
                        }
                    }
                }
                true
            }
            KeyCode::Char(digit @ '1'..='9') => {
                let idx = (digit as usize) - ('1' as usize);
                match self.zen.tab {
                    ZenModeTab::Inbox => {
                        if let Some(card) = working.get(idx) {
                            self.zen.all_clear_selected = idx;
                            self.zen.peeking_target = Some(card.target.clone());
                            self.reconcile_zen_state(outcome);
                            outcome.repaint = true;
                        }
                    }
                    ZenModeTab::Dispatch => {
                        if let Some(card) = deck.get(idx) {
                            self.zen.dispatch_selected = idx;
                            self.zen.dispatch_assigning = Some(card.target.clone());
                            self.reconcile_zen_state(outcome);
                            outcome.repaint = true;
                        }
                    }
                }
                true
            }
            KeyCode::Enter => {
                match self.zen.tab {
                    ZenModeTab::Inbox => {
                        if let Some(card) = working.get(self.zen.all_clear_selected) {
                            self.zen.peeking_target = Some(card.target.clone());
                            self.reconcile_zen_state(outcome);
                            outcome.repaint = true;
                        } else if !deck.is_empty() {
                            self.zen.tab = ZenModeTab::Dispatch;
                            outcome.repaint = true;
                        }
                    }
                    ZenModeTab::Dispatch => {
                        if let Some(card) = deck.get(self.zen.dispatch_selected) {
                            self.zen.dispatch_assigning = Some(card.target.clone());
                            self.reconcile_zen_state(outcome);
                            outcome.repaint = true;
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn handle_zen_mouse_click(
        &mut self,
        point: (u16, u16),
        outcome: &mut ClientShellInput,
    ) -> bool {
        if super::contains(self.hits.zen_status_capsule, point) {
            self.toggle_zen_mode(outcome);
            return true;
        }
        if !self.zen.active {
            return false;
        }
        if super::contains(self.hits.zen_exit_button, point) {
            self.toggle_zen_mode(outcome);
            return true;
        }
        if super::contains(self.hits.zen_inbox_tab, point) {
            if self.zen.tab != ZenModeTab::Inbox || self.zen.dispatch_assigning.is_some() {
                self.zen.tab = ZenModeTab::Inbox;
                self.zen.dispatch_assigning = None;
                self.reconcile_zen_state(outcome);
                outcome.repaint = true;
            }
            return true;
        }
        if super::contains(self.hits.zen_dispatch_tab, point) {
            if self.zen.tab != ZenModeTab::Dispatch {
                self.zen.tab = ZenModeTab::Dispatch;
                self.zen.peeking_target = None;
                self.zen.dispatch_assigning = None;
                self.reconcile_zen_state(outcome);
                outcome.repaint = true;
            } else if self.zen.dispatch_assigning.is_some() {
                self.zen.dispatch_assigning = None;
                outcome.repaint = true;
            }
            return true;
        }
        if super::contains(self.hits.zen_ack_button, point) {
            self.zen_ack_and_next(outcome);
            return true;
        }
        if super::contains(self.hits.zen_skip_button, point) {
            self.zen_skip_current(outcome);
            return true;
        }
        if super::contains(self.hits.zen_unpeek_button, point) {
            self.zen.peeking_target = None;
            self.zen.dispatch_assigning = None;
            outcome.repaint = true;
            return true;
        }
        if super::contains(self.hits.zen_new_worktree_button, point) {
            self.begin_worktree_action(crate::input::KeybindAction::NewWorktree, outcome);
            return true;
        }
        for (idx, (rect, target)) in self.hits.zen_all_clear_rows.iter().enumerate() {
            if super::contains(*rect, point) {
                self.zen.all_clear_selected = idx;
                self.zen.peeking_target = Some(target.clone());
                self.reconcile_zen_state(outcome);
                outcome.repaint = true;
                return true;
            }
        }
        for (idx, (rect, target)) in self.hits.zen_dispatch_rows.iter().enumerate() {
            if super::contains(*rect, point) {
                self.zen.dispatch_selected = idx;
                self.zen.dispatch_assigning = Some(target.clone());
                self.reconcile_zen_state(outcome);
                outcome.repaint = true;
                return true;
            }
        }
        false
    }

    pub(super) fn render_zen_chrome(
        &self,
        buffer: &mut Buffer,
        layout: ClientShellLayout,
        hits: &mut ShellHitMap,
    ) {
        let palette = &self.config.palette;
        let (blocked, done, working, idle) = self.collect_zen_buckets();
        let actionable_total = blocked.len() + done.len();
        let selection = select_zen_top_card(
            &blocked,
            &done,
            self.zen.locked_target.as_ref(),
            &self.zen.skipped_targets,
        );
        let deck = build_dispatch_deck(&idle, &self.zen.recent_acked_seq);

        // 1. Render 2-row Zen Header Bar
        let header = layout.mobile_header;
        if !header.is_empty() {
            buffer.set_style(header, Style::default().bg(palette.panel_bg));
            let mut x = header.x;
            let right_limit = header.right();

            // [ZEN] badge
            let zen_badge = " ZEN ";
            let zen_style = Style::default()
                .fg(palette.accent_foreground())
                .bg(palette.accent)
                .add_modifier(Modifier::BOLD);
            x = put_segment(buffer, x, header.y, right_limit, zen_badge, zen_style);
            x = put_segment(
                buffer,
                x,
                header.y,
                right_limit,
                " ",
                Style::default().bg(palette.panel_bg),
            );

            // [Inbox (N)] tab
            let inbox_label = format!(" Inbox ({actionable_total}) ");
            let inbox_active = self.zen.tab == ZenModeTab::Inbox;
            let inbox_style = if inbox_active {
                Style::default()
                    .fg(palette.text)
                    .bg(palette.surface1)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(palette.overlay1).bg(palette.surface0)
            };
            let inbox_start = x;
            x = put_segment(buffer, x, header.y, right_limit, &inbox_label, inbox_style);
            if self.config.mouse_capture {
                hits.zen_inbox_tab =
                    Rect::new(inbox_start, header.y, x.saturating_sub(inbox_start), 1);
            }
            x = put_segment(
                buffer,
                x,
                header.y,
                right_limit,
                " ",
                Style::default().bg(palette.panel_bg),
            );

            // [Dispatch (M)] tab
            let dispatch_label = format!(" Dispatch ({}) ", deck.len());
            let dispatch_active = self.zen.tab == ZenModeTab::Dispatch;
            let dispatch_style = if dispatch_active {
                Style::default()
                    .fg(palette.text)
                    .bg(palette.surface1)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(palette.overlay1).bg(palette.surface0)
            };
            let dispatch_start = x;
            x = put_segment(
                buffer,
                x,
                header.y,
                right_limit,
                &dispatch_label,
                dispatch_style,
            );
            if self.config.mouse_capture {
                hits.zen_dispatch_tab = Rect::new(
                    dispatch_start,
                    header.y,
                    x.saturating_sub(dispatch_start),
                    1,
                );
            }
            x = put_segment(
                buffer,
                x,
                header.y,
                right_limit,
                "  ",
                Style::default().bg(palette.panel_bg),
            );

            // Right-side action buttons on header row 0
            let mut right_x = header.right();
            let exit_label = " [Exit Zen] ";
            let exit_w = display_width(exit_label).min(right_x.saturating_sub(x));
            if exit_w > 0 {
                right_x = right_x.saturating_sub(exit_w);
                let rect = Rect::new(right_x, header.y, exit_w, 1);
                put_text(
                    buffer,
                    rect.x,
                    rect.y,
                    rect.width,
                    exit_label,
                    Style::default().fg(palette.overlay1).bg(palette.surface0),
                );
                if self.config.mouse_capture {
                    hits.zen_exit_button = rect;
                }
            }

            if self.zen.tab == ZenModeTab::Inbox {
                if let Some(card) = selection.active_card.as_ref() {
                    if selection.remaining_count > 0 {
                        let skip_label = " [Skip ↷] ";
                        let skip_w = display_width(skip_label)
                            .min(right_x.saturating_sub(x.saturating_add(1)));
                        if skip_w > 0 {
                            right_x = right_x.saturating_sub(skip_w + 1);
                            let rect = Rect::new(right_x, header.y, skip_w, 1);
                            put_text(
                                buffer,
                                rect.x,
                                rect.y,
                                rect.width,
                                skip_label,
                                Style::default()
                                    .fg(palette.text)
                                    .bg(palette.surface0)
                                    .add_modifier(Modifier::BOLD),
                            );
                            if self.config.mouse_capture {
                                hits.zen_skip_button = rect;
                            }
                        }
                    }

                    let ack_label = if card.status == AgentStatus::Blocked {
                        " [✓ Confirm & Next] "
                    } else {
                        " [✓ Clear & Next] "
                    };
                    let ack_w =
                        display_width(ack_label).min(right_x.saturating_sub(x.saturating_add(1)));
                    if ack_w > 0 {
                        right_x = right_x.saturating_sub(ack_w + 1);
                        let rect = Rect::new(right_x, header.y, ack_w, 1);
                        let bg = if card.status == AgentStatus::Blocked {
                            palette.red
                        } else {
                            palette.teal
                        };
                        put_text(
                            buffer,
                            rect.x,
                            rect.y,
                            rect.width,
                            ack_label,
                            Style::default()
                                .fg(palette.fill_foreground())
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        );
                        if self.config.mouse_capture {
                            hits.zen_ack_button = rect;
                        }
                    }

                    // Active Card summary on left of header row 0
                    let (pill_text, pill_bg) = if card.status == AgentStatus::Blocked {
                        (" × BLOCKED ", palette.red)
                    } else {
                        (" ✓ DONE ", palette.teal)
                    };
                    x = put_segment(
                        buffer,
                        x,
                        header.y,
                        right_x,
                        pill_text,
                        Style::default()
                            .fg(palette.fill_foreground())
                            .bg(pill_bg)
                            .add_modifier(Modifier::BOLD),
                    );
                    let branch_suffix = card
                        .branch
                        .as_deref()
                        .map(|b| format!(" ({b})"))
                        .unwrap_or_default();
                    let title_suffix = card
                        .title
                        .as_deref()
                        .map(|t| format!(" · {t}"))
                        .unwrap_or_default();
                    let summary = format!(
                        " {} · {}{}{}",
                        card.agent_label, card.workspace_label, branch_suffix, title_suffix
                    );
                    put_text(
                        buffer,
                        x,
                        header.y,
                        right_x.saturating_sub(x),
                        &crate::ui::truncate_end(&summary, right_x.saturating_sub(x) as usize),
                        Style::default()
                            .fg(palette.text)
                            .bg(palette.panel_bg)
                            .add_modifier(Modifier::BOLD),
                    );
                } else if let Some(peek) = self.zen.peeking_target.as_ref() {
                    let back_label = " [← Back to All Clear] ";
                    let back_w =
                        display_width(back_label).min(right_x.saturating_sub(x.saturating_add(1)));
                    if back_w > 0 {
                        right_x = right_x.saturating_sub(back_w + 1);
                        let rect = Rect::new(right_x, header.y, back_w, 1);
                        put_text(
                            buffer,
                            rect.x,
                            rect.y,
                            rect.width,
                            back_label,
                            Style::default()
                                .fg(palette.text)
                                .bg(palette.surface0)
                                .add_modifier(Modifier::BOLD),
                        );
                        if self.config.mouse_capture {
                            hits.zen_unpeek_button = rect;
                        }
                    }
                    if let Some(card) = working
                        .iter()
                        .chain(idle.iter())
                        .find(|c| &c.target == peek)
                    {
                        x = put_segment(
                            buffer,
                            x,
                            header.y,
                            right_x,
                            " ◐ PEEKING ",
                            Style::default()
                                .fg(palette.fill_foreground())
                                .bg(palette.yellow)
                                .add_modifier(Modifier::BOLD),
                        );
                        let info = format!(" {} · {}", card.agent_label, card.workspace_label);
                        put_text(
                            buffer,
                            x,
                            header.y,
                            right_x.saturating_sub(x),
                            &crate::ui::truncate_end(&info, right_x.saturating_sub(x) as usize),
                            Style::default()
                                .fg(palette.text)
                                .bg(palette.panel_bg)
                                .add_modifier(Modifier::BOLD),
                        );
                    }
                } else {
                    put_text(
                        buffer,
                        x,
                        header.y,
                        right_x.saturating_sub(x),
                        " ✓ ALL CLEAR — 0 pending actions",
                        Style::default()
                            .fg(palette.green)
                            .bg(palette.panel_bg)
                            .add_modifier(Modifier::BOLD),
                    );
                }
            } else {
                // Dispatch tab header
                if let Some(assigning) = self.zen.dispatch_assigning.as_ref() {
                    if deck.len() > 1 {
                        let next_label = " [Next Idle ↷] ";
                        let next_w = display_width(next_label)
                            .min(right_x.saturating_sub(x.saturating_add(1)));
                        if next_w > 0 {
                            right_x = right_x.saturating_sub(next_w + 1);
                            let rect = Rect::new(right_x, header.y, next_w, 1);
                            put_text(
                                buffer,
                                rect.x,
                                rect.y,
                                rect.width,
                                next_label,
                                Style::default().fg(palette.text).bg(palette.surface0),
                            );
                            if self.config.mouse_capture {
                                hits.zen_skip_button = rect;
                            }
                        }
                    }
                    let back_label = " [← Worker Deck] ";
                    let back_w =
                        display_width(back_label).min(right_x.saturating_sub(x.saturating_add(1)));
                    if back_w > 0 {
                        right_x = right_x.saturating_sub(back_w + 1);
                        let rect = Rect::new(right_x, header.y, back_w, 1);
                        put_text(
                            buffer,
                            rect.x,
                            rect.y,
                            rect.width,
                            back_label,
                            Style::default()
                                .fg(palette.text)
                                .bg(palette.surface0)
                                .add_modifier(Modifier::BOLD),
                        );
                        if self.config.mouse_capture {
                            hits.zen_unpeek_button = rect;
                        }
                    }
                    if let Some(card) = deck.iter().find(|c| &c.target == assigning) {
                        x = put_segment(
                            buffer,
                            x,
                            header.y,
                            right_x,
                            " ○ ASSIGN TASK ",
                            Style::default()
                                .fg(palette.fill_foreground())
                                .bg(palette.green)
                                .add_modifier(Modifier::BOLD),
                        );
                        let info = format!(
                            " {} · {} (type prompt in terminal below; auto-returns on Working)",
                            card.agent_label, card.workspace_label
                        );
                        put_text(
                            buffer,
                            x,
                            header.y,
                            right_x.saturating_sub(x),
                            &crate::ui::truncate_end(&info, right_x.saturating_sub(x) as usize),
                            Style::default()
                                .fg(palette.text)
                                .bg(palette.panel_bg)
                                .add_modifier(Modifier::BOLD),
                        );
                    }
                } else {
                    put_text(
                        buffer,
                        x,
                        header.y,
                        right_x.saturating_sub(x),
                        " ○ WORKER DISPATCH — Select an idle agent to assign a new task",
                        Style::default()
                            .fg(palette.accent)
                            .bg(palette.panel_bg)
                            .add_modifier(Modifier::BOLD),
                    );
                }
            }

            // Header row 1: queue depth & shortcut hints
            if header.height > 1 {
                let row1_y = header.y + 1;
                let sub_line = format!(
                    " ── Queue: {} blocked · {} done (+{} underneath) · {} working · {} idle · Cleared: {} ",
                    blocked.len(),
                    done.len(),
                    selection.remaining_count,
                    working.len(),
                    deck.len(),
                    self.zen.cleared_count,
                );
                put_text(
                    buffer,
                    header.x,
                    row1_y,
                    header.width,
                    &"─".repeat(header.width as usize),
                    Style::default()
                        .fg(palette.surface_dim)
                        .bg(palette.panel_bg),
                );
                put_text(
                    buffer,
                    header.x,
                    row1_y,
                    header.width,
                    &crate::ui::truncate_end(&sub_line, header.width as usize),
                    Style::default().fg(palette.overlay1).bg(palette.panel_bg),
                );
                let hint = " alt+a: clear & next · alt+n: skip · alt+d: dispatch · alt+z: exit ";
                if header.width > (display_width(&sub_line) + display_width(hint) + 2) {
                    put_right_text(
                        buffer,
                        Rect::new(header.x, row1_y, header.width, 1),
                        row1_y,
                        hint,
                        Style::default().fg(palette.overlay0).bg(palette.panel_bg),
                    );
                }
            }
        }

        // 2. If no terminal pane is being shown, render the All Clear or Dispatch stage in layout.pane_surface
        if !self.zen_shows_terminal_surface() {
            match self.zen.tab {
                ZenModeTab::Inbox => {
                    self.render_zen_all_clear_stage(
                        buffer,
                        layout.pane_surface,
                        &working,
                        &deck,
                        hits,
                    );
                }
                ZenModeTab::Dispatch => {
                    self.render_zen_dispatch_stage(buffer, layout.pane_surface, &deck, hits);
                }
            }
        }
    }

    fn render_zen_all_clear_stage(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        working: &[ZenCardInfo],
        idle_deck: &[ZenCardInfo],
        hits: &mut ShellHitMap,
    ) {
        if area.is_empty() {
            return;
        }
        let palette = &self.config.palette;
        Clear.render(area, buffer);
        buffer.set_style(area, Style::default().fg(palette.text).bg(palette.panel_bg));

        let card_w = 78u16.min(area.width.saturating_sub(2)).max(24);
        let max_working_rows = working.len().clamp(1, 8) as u16;
        let card_h = (11 + max_working_rows).min(area.height).max(8);
        let card_x = area.x + area.width.saturating_sub(card_w) / 2;
        let card_y = area.y + area.height.saturating_sub(card_h) / 2;
        let card = Rect::new(card_x, card_y, card_w, card_h);

        let Some(inner) =
            super::render::overlays::zen_stage_panel(buffer, card, palette.green, palette.panel_bg)
        else {
            return;
        };

        let mut y = inner.y;
        put_text(
            buffer,
            inner.x + 1,
            y,
            inner.width.saturating_sub(2),
            "✓ ALL CLEAR — Time to chill",
            Style::default()
                .fg(palette.green)
                .bg(palette.panel_bg)
                .add_modifier(Modifier::BOLD),
        );
        let cleared_badge = format!("Cleared this session: {} ", self.zen.cleared_count);
        put_right_text(
            buffer,
            Rect::new(inner.x, y, inner.width, 1),
            y,
            &cleared_badge,
            Style::default()
                .fg(palette.teal)
                .bg(palette.panel_bg)
                .add_modifier(Modifier::BOLD),
        );

        y = y.saturating_add(1);
        if y < inner.bottom() {
            put_text(
                buffer,
                inner.x + 1,
                y,
                inner.width.saturating_sub(2),
                "No agents are blocked or awaiting review. New alerts will appear here automatically.",
                Style::default().fg(palette.overlay1).bg(palette.panel_bg),
            );
        }

        y = y.saturating_add(2);
        if y < inner.bottom() {
            let section_title = format!("ACTIVE MISSIONS ({} working)", working.len());
            put_text(
                buffer,
                inner.x + 1,
                y,
                inner.width.saturating_sub(2),
                &section_title,
                Style::default()
                    .fg(palette.yellow)
                    .bg(palette.panel_bg)
                    .add_modifier(Modifier::BOLD),
            );
        }

        y = y.saturating_add(1);
        if working.is_empty() {
            if y < inner.bottom() {
                put_text(
                    buffer,
                    inner.x + 2,
                    y,
                    inner.width.saturating_sub(4),
                    "○ All agents are currently idle.",
                    Style::default().fg(palette.overlay0).bg(palette.panel_bg),
                );
                y = y.saturating_add(1);
            }
        } else {
            for (idx, item) in working.iter().take(8).enumerate() {
                if y >= inner.bottom().saturating_sub(3) {
                    break;
                }
                let row_rect = Rect::new(inner.x + 1, y, inner.width.saturating_sub(2), 1);
                let selected = idx == self.zen.all_clear_selected;
                let row_bg = if selected {
                    palette.active_row_bg
                } else {
                    palette.surface0
                };
                buffer.set_style(row_rect, Style::default().bg(row_bg));
                let marker = if selected { "▸" } else { " " };
                let branch = item
                    .branch
                    .as_deref()
                    .map(|b| format!(" ({b})"))
                    .unwrap_or_default();
                let title = item
                    .title
                    .as_deref()
                    .map(|t| format!(" · {t}"))
                    .unwrap_or_default();
                let line = format!(
                    " {marker} [{}] ◐ {} · {}{}{}",
                    idx + 1,
                    item.agent_label,
                    item.workspace_label,
                    branch,
                    title
                );
                put_text(
                    buffer,
                    row_rect.x,
                    row_rect.y,
                    row_rect.width,
                    &crate::ui::truncate_end(&line, row_rect.width.saturating_sub(10) as usize),
                    Style::default()
                        .fg(if selected {
                            palette.text
                        } else {
                            palette.subtext0
                        })
                        .bg(row_bg)
                        .add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );
                put_right_text(
                    buffer,
                    row_rect,
                    row_rect.y,
                    " [↵ Peek] ",
                    Style::default().fg(palette.yellow).bg(row_bg),
                );
                if self.config.mouse_capture {
                    hits.zen_all_clear_rows
                        .push((row_rect, item.target.clone()));
                }
                y = y.saturating_add(1);
            }
        }

        let footer_y = inner.bottom().saturating_sub(2);
        if footer_y > y {
            let dispatch_btn = format!(" [d / Tab] Dispatch to {} Idle Agents ", idle_deck.len());
            let new_wt_btn = " [n] + New Worktree ";
            let mut bx = inner.x + 1;
            let dw = display_width(&dispatch_btn).min(inner.right().saturating_sub(bx));
            if dw > 0 {
                let d_rect = Rect::new(bx, footer_y, dw, 1);
                put_text(
                    buffer,
                    d_rect.x,
                    d_rect.y,
                    d_rect.width,
                    &dispatch_btn,
                    Style::default()
                        .fg(palette.accent_foreground())
                        .bg(palette.accent)
                        .add_modifier(Modifier::BOLD),
                );
                if self.config.mouse_capture {
                    hits.zen_dispatch_tab = d_rect;
                }
                bx = bx.saturating_add(dw + 2);
            }
            let nw = display_width(new_wt_btn).min(inner.right().saturating_sub(bx));
            if nw > 0 {
                let n_rect = Rect::new(bx, footer_y, nw, 1);
                put_text(
                    buffer,
                    n_rect.x,
                    n_rect.y,
                    n_rect.width,
                    new_wt_btn,
                    Style::default()
                        .fg(palette.text)
                        .bg(palette.surface0)
                        .add_modifier(Modifier::BOLD),
                );
                if self.config.mouse_capture {
                    hits.zen_new_worktree_button = n_rect;
                }
            }
        }
    }

    fn render_zen_dispatch_stage(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        idle_deck: &[ZenCardInfo],
        hits: &mut ShellHitMap,
    ) {
        if area.is_empty() {
            return;
        }
        let palette = &self.config.palette;
        Clear.render(area, buffer);
        buffer.set_style(area, Style::default().fg(palette.text).bg(palette.panel_bg));

        let card_w = 80u16.min(area.width.saturating_sub(2)).max(24);
        let max_rows = idle_deck.len().clamp(1, 9) as u16;
        let card_h = (10 + max_rows).min(area.height).max(8);
        let card_x = area.x + area.width.saturating_sub(card_w) / 2;
        let card_y = area.y + area.height.saturating_sub(card_h) / 2;
        let card = Rect::new(card_x, card_y, card_w, card_h);

        let Some(inner) = super::render::overlays::zen_stage_panel(
            buffer,
            card,
            palette.accent,
            palette.panel_bg,
        ) else {
            return;
        };

        let mut y = inner.y;
        put_text(
            buffer,
            inner.x + 1,
            y,
            inner.width.saturating_sub(2),
            "○ WORKER DISPATCH — Assign Next Mission",
            Style::default()
                .fg(palette.accent)
                .bg(palette.panel_bg)
                .add_modifier(Modifier::BOLD),
        );
        put_right_text(
            buffer,
            Rect::new(inner.x, y, inner.width, 1),
            y,
            &format!("Available Idle Workers: {} ", idle_deck.len()),
            Style::default().fg(palette.green).bg(palette.panel_bg),
        );

        y = y.saturating_add(1);
        if y < inner.bottom() {
            put_text(
                buffer,
                inner.x + 1,
                y,
                inner.width.saturating_sub(2),
                "Ordered by Most Recently Used (MRU). Press Enter or 1-9 to connect terminal and send prompt.",
                Style::default().fg(palette.overlay1).bg(palette.panel_bg),
            );
        }

        y = y.saturating_add(2);
        if idle_deck.is_empty() {
            if y < inner.bottom() {
                put_text(
                    buffer,
                    inner.x + 2,
                    y,
                    inner.width.saturating_sub(4),
                    "No idle agents available right now. Press [n] to create a new worktree.",
                    Style::default().fg(palette.overlay0).bg(palette.panel_bg),
                );
                y = y.saturating_add(1);
            }
        } else {
            for (idx, worker) in idle_deck.iter().take(9).enumerate() {
                if y >= inner.bottom().saturating_sub(2) {
                    break;
                }
                let row_rect = Rect::new(inner.x + 1, y, inner.width.saturating_sub(2), 1);
                let selected = idx == self.zen.dispatch_selected;
                let row_bg = if selected {
                    palette.active_row_bg
                } else {
                    palette.surface0
                };
                buffer.set_style(row_rect, Style::default().bg(row_bg));
                let marker = if selected { "▸" } else { " " };
                let branch = worker
                    .branch
                    .as_deref()
                    .map(|b| format!(" ({b})"))
                    .unwrap_or_default();
                let title = worker
                    .title
                    .as_deref()
                    .map(|t| format!(" · {t}"))
                    .unwrap_or_default();
                let line = format!(
                    " {marker} [{}] ○ {} · {}{}{}",
                    idx + 1,
                    worker.agent_label,
                    worker.workspace_label,
                    branch,
                    title
                );
                put_text(
                    buffer,
                    row_rect.x,
                    row_rect.y,
                    row_rect.width,
                    &crate::ui::truncate_end(&line, row_rect.width.saturating_sub(14) as usize),
                    Style::default()
                        .fg(if selected {
                            palette.text
                        } else {
                            palette.subtext0
                        })
                        .bg(row_bg)
                        .add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );
                put_right_text(
                    buffer,
                    row_rect,
                    row_rect.y,
                    " [↵ Assign] ",
                    Style::default()
                        .fg(if selected {
                            palette.accent
                        } else {
                            palette.green
                        })
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                );
                if self.config.mouse_capture {
                    hits.zen_dispatch_rows
                        .push((row_rect, worker.target.clone()));
                }
                y = y.saturating_add(1);
            }
        }

        let footer_y = inner.bottom().saturating_sub(1);
        if footer_y >= y {
            let new_wt_btn = " [n] + New Worktree ";
            let nw = display_width(new_wt_btn).min(inner.width.saturating_sub(2));
            if nw > 0 {
                let n_rect = Rect::new(inner.x + 1, footer_y, nw, 1);
                put_text(
                    buffer,
                    n_rect.x,
                    n_rect.y,
                    n_rect.width,
                    new_wt_btn,
                    Style::default()
                        .fg(palette.text)
                        .bg(palette.surface0)
                        .add_modifier(Modifier::BOLD),
                );
                if self.config.mouse_capture {
                    hits.zen_new_worktree_button = n_rect;
                }
            }
            put_right_text(
                buffer,
                Rect::new(inner.x, footer_y, inner.width.saturating_sub(1), 1),
                footer_y,
                "↑↓/1-9 select · ↵ assign · d/Tab back to Inbox",
                Style::default().fg(palette.overlay0).bg(palette.panel_bg),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ClientShellAgent, PaneSurfacePane, SurfaceRect};

    fn test_surface(revision: u64) -> PaneSurfaceFrame {
        let surface_buffer = Buffer::with_lines(["LIVE", "PANE"]);
        PaneSurfaceFrame {
            boot_id: "boot-1".into(),
            projection_revision: revision,
            surface_revision: 1,
            frame: FrameData::from_ratatui_buffer_with_hyperlinks(&surface_buffer, None, &[]),
            panes: vec![PaneSurfacePane {
                pane_id: "pane_1".into(),
                content_revision: 0,
                rect: SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                inner_rect: SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                scrollbar_rect: None,
                scroll: None,
                focused: true,
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                alternate_screen_active: false,
                pixel_width: 0,
                pixel_height: 0,
            }],
            splits: Vec::new(),
            popup: None,
            graphics: Default::default(),
        }
    }

    fn sample_card(pane_id: &str, status: AgentStatus, recency: u64) -> ZenCardInfo {
        ZenCardInfo {
            target: ZenTarget {
                endpoint_id: ClientEndpointId::Local,
                pane_id: pane_id.to_owned(),
            },
            endpoint_label: "Local".to_owned(),
            workspace_id: "ws_1".to_owned(),
            workspace_label: format!("ws-{pane_id}"),
            branch: Some("main".to_owned()),
            tab_label: Some("1".to_owned()),
            agent_label: "claude".to_owned(),
            title: Some(format!("task-{pane_id}")),
            status,
            state_label: status_text(status).to_owned(),
            state_change_seq: recency,
            recency,
        }
    }

    #[test]
    fn select_zen_top_card_prioritizes_blocked_and_maintains_sticky_lock() {
        let b1 = sample_card("p1", AgentStatus::Blocked, 10);
        let d1 = sample_card("p2", AgentStatus::Done, 20);

        // Initial selection picks Blocked over Done even if Done has higher recency
        let sel = select_zen_top_card(
            std::slice::from_ref(&b1),
            std::slice::from_ref(&d1),
            None,
            &[],
        );
        assert_eq!(sel.active_card.as_ref().unwrap().target.pane_id, "p1");
        assert_eq!(sel.remaining_count, 1);
        assert!(!sel.locked_card_resolved);

        // If p2 is locked, a newly arrived Blocked card b1 does NOT interrupt p2
        let locked_p2 = d1.target.clone();
        let sel_locked = select_zen_top_card(
            std::slice::from_ref(&b1),
            std::slice::from_ref(&d1),
            Some(&locked_p2),
            &[],
        );
        assert_eq!(
            sel_locked.active_card.as_ref().unwrap().target.pane_id,
            "p2"
        );
        assert_eq!(sel_locked.remaining_count, 1);
        assert!(!sel_locked.locked_card_resolved);

        // Once p2 leaves actionable pool, locked_card_resolved is true and b1 is selected
        let sel_resolved =
            select_zen_top_card(std::slice::from_ref(&b1), &[], Some(&locked_p2), &[]);
        assert_eq!(
            sel_resolved.active_card.as_ref().unwrap().target.pane_id,
            "p1"
        );
        assert_eq!(sel_resolved.remaining_count, 0);
        assert!(sel_resolved.locked_card_resolved);
    }

    #[test]
    fn compute_next_skipped_order_rotates_and_wraps_cleanly() {
        let c1 = sample_card("p1", AgentStatus::Blocked, 1);
        let c2 = sample_card("p2", AgentStatus::Blocked, 2);
        let c3 = sample_card("p3", AgentStatus::Done, 3);
        let pool = vec![c1.clone(), c2.clone(), c3.clone()];

        let (next1, skipped1) = compute_next_skipped_order(&pool, &c1.target, &[]);
        assert_eq!(next1.as_ref().unwrap().pane_id, "p2");
        assert_eq!(skipped1.len(), 1);

        let (next2, skipped2) = compute_next_skipped_order(&pool, &c2.target, &skipped1);
        assert_eq!(next2.as_ref().unwrap().pane_id, "p3");
        assert_eq!(skipped2.len(), 2);

        // Full cycle completed -> wraps back to p1
        let (next3, skipped3) = compute_next_skipped_order(&pool, &c3.target, &skipped2);
        assert_eq!(next3.as_ref().unwrap().pane_id, "p1");
        assert_eq!(skipped3, vec![c3.target]);
    }

    #[test]
    fn build_dispatch_deck_sorts_by_recent_zen_ack_then_recency() {
        let i1 = sample_card("p1", AgentStatus::Idle, 10);
        let i2 = sample_card("p2", AgentStatus::Idle, 50);
        let i3 = sample_card("p3", AgentStatus::Idle, 30);
        let mut recent_acked = HashMap::new();
        recent_acked.insert(i1.target.clone(), 5);

        let deck = build_dispatch_deck(&[i1, i2, i3], &recent_acked);
        let order: Vec<&str> = deck.iter().map(|c| c.target.pane_id.as_str()).collect();
        assert_eq!(order, vec!["p1", "p2", "p3"]);
    }

    #[test]
    fn zen_mode_workflow_handles_inbox_skip_ack_all_clear_and_dispatch() {
        let mut snap = crate::client::shell::tests::snapshot();
        snap.panes.push(crate::protocol::ClientShellPane {
            pane_id: "pane_2".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            label: None,
            cwd: Some("/repo".into()),
            foreground_cwd: Some("/repo".into()),
            focused: false,
            right_click_passthrough: false,
        });
        snap.panes.push(crate::protocol::ClientShellPane {
            pane_id: "pane_3".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            label: None,
            cwd: Some("/repo".into()),
            foreground_cwd: Some("/repo".into()),
            focused: false,
            right_click_passthrough: false,
        });
        snap.agents = vec![
            ClientShellAgent {
                pane_id: "pane_1".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                name: Some("claude-1".into()),
                display_agent: None,
                agent: Some("claude".into()),
                title: Some("Auth prompt".into()),
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: AgentStatus::Blocked,
                state_change_seq: 1,
                state_labels: Vec::new(),
                tokens: Vec::new(),
                focused: true,
            },
            ClientShellAgent {
                pane_id: "pane_2".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                name: Some("gemini-2".into()),
                display_agent: None,
                agent: Some("gemini".into()),
                title: Some("Refactor complete".into()),
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: AgentStatus::Working,
                state_change_seq: 2,
                state_labels: Vec::new(),
                tokens: Vec::new(),
                focused: false,
            },
            ClientShellAgent {
                pane_id: "pane_3".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                name: Some("codex-3".into()),
                display_agent: None,
                agent: Some("codex".into()),
                title: Some("Idle worker".into()),
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: AgentStatus::Idle,
                state_change_seq: 3,
                state_labels: Vec::new(),
                tokens: Vec::new(),
                focused: false,
            },
        ];

        let mut state = ClientShellState::new(ClientShellConfig::from_config(&Config::default()));
        state.set_snapshot(Box::new(snap.clone()));
        state.set_pane_surface(test_surface(1));

        // Transition pane_2 from Working -> Done so it becomes an unacknowledged Done card
        snap.revision = 2;
        snap.agents[1].agent_status = AgentStatus::Done;
        snap.agents[1].state_change_seq = 4;
        state.set_snapshot(Box::new(snap.clone()));
        state.set_pane_surface(test_surface(2));

        // Normal tab bar renders the global status summary capsule
        let normal_frame = state.compose(106, 24).expect("normal frame");
        let top_row: String = normal_frame.cells[..106]
            .iter()
            .map(|c| c.symbol.as_str())
            .collect();
        assert!(top_row.contains("× 1 blocked"), "top_row: {top_row}");
        assert!(top_row.contains("✓ 1 done"), "top_row: {top_row}");
        assert!(state.hits.zen_status_capsule.width > 0);

        // Enter Zen Mode
        let mut outcome = ClientShellInput::default();
        state.toggle_zen_mode(&mut outcome);
        assert!(state.zen.active);
        assert_eq!(
            state.zen.locked_target.as_ref().map(|t| t.pane_id.as_str()),
            Some("pane_1")
        );

        // Skip pane_1 -> rotates to pane_2 (Done)
        state.zen_skip_current(&mut outcome);
        assert_eq!(
            state.zen.locked_target.as_ref().map(|t| t.pane_id.as_str()),
            Some("pane_2")
        );

        // Ack & Next on pane_2 -> clears pane_2, increments cleared_count, returns to pane_1
        state.zen_ack_and_next(&mut outcome);
        assert_eq!(state.zen.cleared_count, 1);
        assert_eq!(
            state.zen.locked_target.as_ref().map(|t| t.pane_id.as_str()),
            Some("pane_1")
        );

        // Resolve pane_1 by transitioning it to Working -> auto-advances to All Clear!
        let mut snap3 = (**state.snapshot.as_ref().unwrap()).clone();
        snap3.revision = 3;
        snap3.agents[0].agent_status = AgentStatus::Working;
        snap3.agents[0].state_change_seq = 5;
        state.set_snapshot(Box::new(snap3));
        state.set_pane_surface(test_surface(3));

        let all_clear_frame = state.compose(106, 24).expect("all clear frame");
        let text: String = all_clear_frame
            .cells
            .iter()
            .map(|c| c.symbol.as_str())
            .collect();
        assert_eq!(state.zen.cleared_count, 2);
        assert!(text.contains("ALL CLEAR"), "all_clear: {text}");
        assert!(state.hits.panes.is_empty());

        // Switch to Dispatch tab and assign idle worker
        state.zen_toggle_dispatch(&mut outcome);
        assert_eq!(state.zen.tab, ZenModeTab::Dispatch);
        let dispatch_frame = state.compose(106, 24).expect("dispatch frame");
        let dispatch_text: String = dispatch_frame
            .cells
            .iter()
            .map(|c| c.symbol.as_str())
            .collect();
        assert!(
            dispatch_text.contains("WORKER DISPATCH"),
            "dispatch: {dispatch_text}"
        );

        // Press Enter on the Dispatch deck to connect terminal to top idle worker (pane_2, most recently acked!)
        let enter_key = crate::input::TerminalKey::new(KeyCode::Enter, KeyModifiers::empty());
        assert!(state.handle_zen_stage_key(&enter_key, &mut outcome));
        assert_eq!(
            state
                .zen
                .dispatch_assigning
                .as_ref()
                .map(|t| t.pane_id.as_str()),
            Some("pane_2")
        );
        assert!(state.zen_shows_terminal_surface());
    }
}
