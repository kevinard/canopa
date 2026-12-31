use std::collections::{HashMap, HashSet};

use crate::config::ModuleActionsConfig;
use crate::modules::{
    Module, ModuleCapabilities, ModuleId, ModuleInteractionProfile, ModuleKind, ModuleState, Zone,
    descriptor_for_kind,
};

pub(super) struct ModuleRuntime {
    store: super::module_store::ModuleStore,
    states: HashMap<ModuleId, ModuleState>,
    subscription_generations: HashMap<ModuleId, u64>,
    actions: HashMap<ModuleId, ModuleActionsConfig>,
    interactions: HashMap<ModuleId, ModuleInteractionProfile>,
    dynamic_family_inputs: HashMap<ModuleId, super::dynamic_modules::DynamicModuleFamilyInput>,
    /// Live state of built-in providers that Quick settings links to, by name.
    provider_status: HashMap<String, ProviderStatus>,
}

/// What a Quick settings link to a provider shows without opening it: a short
/// status and, for a radio, its switch.
#[derive(Debug, Clone)]
pub(super) struct ProviderStatus {
    pub summary: String,
    pub switch: Option<(bool, super::Message)>,
    /// A level set inline from Quick settings, 1–100.
    pub level: Option<crate::modules::render::LevelControl>,
}

pub(super) struct BarModuleRenderRequest<'a> {
    pub id: ModuleId,
    pub window: iced::window::Id,
    pub edge: &'a crate::config::Edge,
    pub expanded: bool,
    pub style: &'a crate::config::Style,
    pub state_override: Option<ModuleState>,
}

pub(super) struct ModuleDetailRenderRequest<'a> {
    pub id: ModuleId,
    pub style: &'a crate::config::Style,
    pub session: Option<&'a crate::modules::ModuleDetailSession>,
    pub state_override: Option<ModuleState>,
}

pub(super) struct ModuleDetailSizeRequest<'a> {
    pub id: ModuleId,
    pub style: &'a crate::config::Style,
    pub session: Option<&'a crate::modules::ModuleDetailSession>,
    pub state_override: Option<ModuleState>,
}

pub(super) struct BarPanelModuleRenderRequest<'a> {
    pub detail: ModuleDetailRenderRequest<'a>,
    pub window: iced::window::Id,
    pub focused: bool,
    pub footer: bool,
    pub paired_toggle: bool,
}

pub(super) enum ModuleRuntimeIntent<'a> {
    ApplyDataSourceState(crate::modules::data_source::ModuleDataSourceState),
    MarkDataSourceUnavailable(crate::modules::data_source::ModuleDataSourceIdentity),
    ApplyModuleState {
        id: ModuleId,
        state: ModuleState,
    },
    ApplyStateToKind {
        kind: ModuleKind,
        state: ModuleState,
    },
    ModuleInteraction {
        id: ModuleId,
        event: crate::modules::InteractionEvent,
        origin_window: iced::window::Id,
    },
    ModuleDetailUpdate {
        target: ModuleId,
        session: &'a mut crate::modules::ModuleDetailSession,
        message: crate::modules::ModuleDetailMessage,
    },
    ApplyDynamicModuleReconciliation(super::dynamic_modules::DynamicModuleReconciliationPlan),
}

#[derive(Debug, Clone)]
pub(super) enum ModuleRuntimeEffect {
    RunPanelAction {
        origin_window: iced::window::Id,
        origin: crate::surface::panel::PanelOrigin,
        action: crate::config::PanelAction,
    },
    RequestActionAnchor {
        origin_window: iced::window::Id,
        module: ModuleId,
        action: crate::config::PanelAction,
    },
    EmitMessage(super::Message),
    ClearSurfaceModuleRefs(Vec<ModuleId>),
    RequestForegroundPanelAction {
        action: crate::config::PanelAction,
    },
    CloseActivePanel,
}

impl ModuleRuntime {
    pub(super) fn from_modules_with_actions(
        modules: Vec<(Zone, Box<dyn Module>, ModuleActionsConfig)>,
    ) -> Self {
        let mut actions = HashMap::new();
        let mut interactions = HashMap::new();
        let ordered = modules
            .into_iter()
            .map(|(zone, module, module_actions)| {
                let id = module.id();
                if module_actions != ModuleActionsConfig::default() {
                    actions.insert(id.clone(), module_actions);
                }
                if let Some(descriptor) = descriptor_for_kind(module.kind()) {
                    interactions.insert(id.clone(), descriptor.interactions);
                }
                (zone, module)
            })
            .collect();

        Self {
            store: super::module_store::ModuleStore::from_modules(ordered),
            states: HashMap::new(),
            subscription_generations: HashMap::new(),
            actions,
            interactions,
            dynamic_family_inputs: HashMap::new(),
            provider_status: HashMap::new(),
        }
    }

    pub(super) fn set_provider_status(&mut self, provider: &str, status: Option<ProviderStatus>) {
        match status {
            Some(status) => {
                self.provider_status.insert(provider.to_owned(), status);
            }
            None => {
                self.provider_status.remove(provider);
            }
        }
    }

    /// Whether a module links to a provider that currently offers a switch.
    pub(super) fn has_provider_switch(&self, id: &ModuleId) -> bool {
        match self.action_for(id, &crate::config::ActionTrigger::Click) {
            Some(crate::config::PanelAction::OpenProvider(name)) => self
                .provider_status
                .get(name)
                .is_some_and(|status| status.switch.is_some()),
            _ => false,
        }
    }

    /// What every module does when used.
    pub(super) fn module_actions(
        &self,
    ) -> impl Iterator<Item = (&ModuleId, &crate::config::PanelAction)> {
        self.actions.iter().flat_map(|(id, actions)| {
            actions
                .bindings
                .iter()
                .map(move |binding| (id, &binding.action))
        })
    }

    /// Whether a module opens `provider` when clicked.
    pub(super) fn opens_provider(&self, provider: &str) -> bool {
        self.actions.values().any(|actions| {
            actions.bindings.iter().any(|binding| {
                matches!(&binding.action, crate::config::PanelAction::OpenProvider(name) if name == provider)
            })
        })
    }

    /// Reuse state and subscription identity only for unchanged configured instances.
    pub(super) fn inherit_configuration(
        &mut self,
        previous: &Self,
        old: &crate::config::Config,
        new: &crate::config::Config,
        generation: u64,
    ) {
        self.provider_status = previous.provider_status.clone();
        for (_, module) in self.store.iter() {
            let id = module.id();
            let name = id.configured_name();
            let unchanged = old.modules.iter().find(|entry| entry.name == name)
                == new.modules.iter().find(|entry| entry.name == name)
                && previous.kind_for(&id) == Some(module.kind());
            let generation = if unchanged {
                if let Some(state) = previous.states.get(&id) {
                    self.states.insert(id.clone(), state.clone());
                }
                previous.subscription_generation(&id)
            } else {
                generation
            };
            self.subscription_generations.insert(id, generation);
        }
    }

    pub(super) fn accepts_subscription_event(&self, id: &ModuleId, generation: u64) -> bool {
        self.store.get(id).is_some() && self.subscription_generation(id) == generation
    }

    fn subscription_generation(&self, id: &ModuleId) -> u64 {
        self.subscription_generations.get(id).copied().unwrap_or(0)
    }

    pub(super) fn set_dynamic_module_family_inputs(
        &mut self,
        inputs: HashMap<ModuleId, super::dynamic_modules::DynamicModuleFamilyInput>,
    ) {
        self.dynamic_family_inputs = inputs;
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.store.len()
    }

    pub(super) fn state(&self, id: &ModuleId) -> Option<&ModuleState> {
        self.states.get(id)
    }

    pub(super) fn set_state(&mut self, id: ModuleId, state: ModuleState) {
        if self.states.get(&id) != Some(&state) {
            self.states.insert(id, state);
        }
    }

    pub(super) fn apply_outcomes(
        &mut self,
        outcomes: Vec<(ModuleId, crate::modules::data_source::ModuleInstanceOutcome)>,
    ) {
        for (id, outcome) in outcomes {
            self.set_state(id, outcome.into_module_state());
        }
    }

    pub(super) fn handle(&mut self, intent: ModuleRuntimeIntent<'_>) -> Vec<ModuleRuntimeEffect> {
        match intent {
            ModuleRuntimeIntent::ApplyDataSourceState(state) => {
                self.apply_data_source_state(state);
            }
            ModuleRuntimeIntent::MarkDataSourceUnavailable(identity) => {
                self.mark_data_source_unavailable(identity);
            }
            ModuleRuntimeIntent::ApplyModuleState { id, state } => {
                self.set_state(id, state);
            }
            ModuleRuntimeIntent::ApplyStateToKind { kind, state } => {
                let ids = self.store.ids_by_kind(kind).to_vec();
                for id in ids {
                    self.set_state(id, state.clone());
                }
            }
            ModuleRuntimeIntent::ModuleInteraction {
                id,
                event,
                origin_window,
            } => {
                return self.handle_module_interaction(id, event, origin_window);
            }
            ModuleRuntimeIntent::ModuleDetailUpdate {
                target,
                session,
                message,
            } => {
                return self.handle_module_detail_update(target, session, message);
            }
            ModuleRuntimeIntent::ApplyDynamicModuleReconciliation(plan) => {
                return self.apply_dynamic_module_reconciliation_plan(plan);
            }
        }
        Vec::new()
    }

    fn apply_dynamic_module_reconciliation_plan(
        &mut self,
        plan: super::dynamic_modules::DynamicModuleReconciliationPlan,
    ) -> Vec<ModuleRuntimeEffect> {
        if plan.is_empty() {
            return Vec::new();
        }

        let stale_child_ids = plan.stale_child_ids.clone();
        for parent in plan.parent_reconciliations {
            let mut existing =
                self.take_dynamic_children_by_id(&parent.parent_name, parent.child_kind);
            let mut children = Vec::with_capacity(parent.children.len());
            for planned in parent.children {
                match planned {
                    super::dynamic_modules::PlannedDynamicChild::Insert(child) => {
                        children.push(child);
                    }
                    super::dynamic_modules::PlannedDynamicChild::UpdateWorkspace {
                        id,
                        workspace,
                    } => {
                        if let Some(mut child) = existing.remove(&id) {
                            if let Some(dynamic) = child.dynamic_instance_mut() {
                                dynamic.update_workspace(&workspace);
                            }
                            children.push(child);
                        }
                    }
                }
            }

            for child in children.into_iter().rev() {
                self.insert_with_actions(
                    parent.insert_after_index + 1,
                    (parent.zone.clone(), child),
                    parent.actions.clone(),
                    parent.interactions,
                );
            }
        }

        self.prune_metadata_to_retained_ids();
        if stale_child_ids.is_empty() {
            Vec::new()
        } else {
            vec![ModuleRuntimeEffect::ClearSurfaceModuleRefs(stale_child_ids)]
        }
    }

    pub(super) fn create_module_detail_session(
        &self,
        id: &ModuleId,
    ) -> Option<crate::modules::ModuleDetailSession> {
        let module = self.get(id)?;
        let state = self.states.get(id).unwrap_or(&ModuleState::Empty);
        module
            .module_detail()
            .and_then(|detail| detail.create_module_detail_session(state))
    }

    fn handle_module_detail_update(
        &mut self,
        target: ModuleId,
        session: &mut crate::modules::ModuleDetailSession,
        message: crate::modules::ModuleDetailMessage,
    ) -> Vec<ModuleRuntimeEffect> {
        let Some(module) = self.get_mut(&target) else {
            return Vec::new();
        };
        let Some(detail) = module.module_detail_mut() else {
            return Vec::new();
        };
        let update = detail.update_module_detail_session(session, message);
        Self::module_detail_update_effects(update)
    }

    fn module_detail_update_effects(
        update: crate::modules::ModuleDetailUpdate,
    ) -> Vec<ModuleRuntimeEffect> {
        update
            .effects
            .into_iter()
            .filter_map(|effect| match effect {
                crate::modules::ModuleDetailEffect::App(app_effect) => match app_effect {
                    crate::modules::ModuleDetailAppEffect::PanelAction(action) => {
                        Some(ModuleRuntimeEffect::RequestForegroundPanelAction { action })
                    }
                    crate::modules::ModuleDetailAppEffect::ClosePanel => {
                        Some(ModuleRuntimeEffect::CloseActivePanel)
                    }
                },
                crate::modules::ModuleDetailEffect::Module(_module_effect) => None,
            })
            .collect()
    }

    fn handle_module_interaction(
        &self,
        id: ModuleId,
        event: crate::modules::InteractionEvent,
        origin_window: iced::window::Id,
    ) -> Vec<ModuleRuntimeEffect> {
        if let Some(action) = event
            .trigger()
            .and_then(|trigger| self.action_for(&id, &trigger).cloned())
        {
            let module_name = self.configured_module_name_for_instance(&id);
            tracing::debug!(
                target: "canopa_shell::modules",
                module_name,
                has_anchor = super::panel::panel_action_needs_anchor(&action),
                "dispatching configured module action"
            );
            if super::panel::panel_action_needs_anchor(&action) {
                return vec![ModuleRuntimeEffect::RequestActionAnchor {
                    origin_window,
                    module: id,
                    action,
                }];
            }
            return vec![ModuleRuntimeEffect::RunPanelAction {
                origin_window,
                origin: crate::surface::panel::PanelOrigin::Module(id),
                action,
            }];
        }

        if let Some(message) = self.module_owned_interaction(&id, event, origin_window) {
            let module_name = self.configured_module_name_for_instance(&id);
            tracing::trace!(
                target: "canopa_shell::modules",
                module_name,
                "module interaction produced app message"
            );
            return vec![ModuleRuntimeEffect::EmitMessage(message)];
        }

        Vec::new()
    }

    fn apply_data_source_state(
        &mut self,
        state: crate::modules::data_source::ModuleDataSourceState,
    ) {
        let identity = state.identity();
        let outcomes: Vec<_> = self
            .data_source_dependents(identity)
            .into_iter()
            .filter_map(|id| {
                self.get(&id)
                    .and_then(|module| module.data_source())
                    .map(|source| (id, source.map_data_source_state(&state)))
            })
            .collect();
        self.apply_outcomes(outcomes);
    }

    fn mark_data_source_unavailable(
        &mut self,
        identity: crate::modules::data_source::ModuleDataSourceIdentity,
    ) {
        for id in self.data_source_dependents(identity) {
            self.set_state(id, ModuleState::Unavailable);
        }
    }

    pub(super) fn render_bar_module<'a>(
        &'a self,
        request: BarModuleRenderRequest<'_>,
    ) -> Option<iced::Element<'a, super::Message>> {
        let module = self.get(&request.id)?;
        let state = request
            .state_override
            .as_ref()
            .or_else(|| self.states.get(&request.id))
            .unwrap_or(&ModuleState::Empty);
        Some(render_bar_form(module, state, &request))
    }

    pub(super) fn has_content(
        &self,
        id: &ModuleId,
        state: &ModuleState,
        mode: crate::config::FormatMode,
    ) -> bool {
        self.get(id)
            .is_some_and(|module| module.has_content(state, mode))
    }

    pub(super) fn render_module_detail<'a>(
        &'a self,
        request: ModuleDetailRenderRequest<'a>,
    ) -> Option<iced::Element<'a, super::Message>> {
        let module = self.get(&request.id)?;
        let state = request
            .state_override
            .as_ref()
            .or_else(|| self.states.get(&request.id))
            .unwrap_or(&ModuleState::Empty);
        if let Some(session) = request.session
            && let Some(element) =
                module.render_detail_session_with_style(state, request.style, session)
        {
            return Some(element);
        }
        if let Some(element) = module.render_detail_with_style(state, request.style) {
            return Some(element);
        }
        Some(module.render_panel_with_style(state, request.style))
    }

    pub(super) fn has_bar_panel_content(&self, id: &ModuleId, state: &ModuleState) -> bool {
        self.get(id)
            .is_some_and(|module| module.has_bar_panel_content(state))
    }

    pub(super) fn render_bar_panel_module<'a>(
        &'a self,
        request: BarPanelModuleRenderRequest<'a>,
    ) -> Option<iced::Element<'a, super::Message>> {
        let module = self.get(&request.detail.id)?;
        let state = request
            .detail
            .state_override
            .as_ref()
            .or_else(|| self.states.get(&request.detail.id))
            .unwrap_or(&ModuleState::Empty);
        let profile = self.interaction_profile_for(&request.detail.id);
        let message = |event| {
            super::Message::Panel(super::messages::PanelEvent::ModuleInteraction {
                window: request.window,
                target: request.detail.id.clone(),
                event,
            })
        };
        let opens_provider =
            match self.action_for(&request.detail.id, &crate::config::ActionTrigger::Click) {
                Some(crate::config::PanelAction::OpenProvider(name)) => Some(name.clone()),
                _ => None,
            };
        // Power & display names the battery charge when a battery is present;
        // other built-in providers report their own status.
        // The volume card names the default output, as the Sound panel would.
        let status = opens_provider
            .as_deref()
            .or((module.kind() == ModuleKind::Volume).then_some("audio"))
            .and_then(|provider| self.provider_status.get(provider));
        let provider_summary = (opens_provider.as_deref() == Some("power"))
            .then(|| self.store.ids_by_kind(ModuleKind::Battery).first().cloned())
            .flatten()
            .and_then(|id| self.states.get(&id))
            .and_then(crate::modules::battery::panel_summary)
            .or_else(|| status.map(|status| status.summary.clone()));
        let provider_switch = status.and_then(|status| status.switch.clone());
        let provider_level = status.and_then(|status| status.level);
        let context = crate::modules::render::PanelModuleContext {
            primary: (profile.primary_activation || profile.secondary_activation)
                .then(|| module.bar_panel_activation(state, request.window))
                .flatten()
                .map(message),
            scroll_up: profile
                .scroll
                .then(|| message(crate::modules::InteractionEvent::ScrollUp)),
            scroll_down: profile
                .scroll
                .then(|| message(crate::modules::InteractionEvent::ScrollDown)),
            focused: request.focused,
            footer: request.footer,
            paired_toggle: request.paired_toggle,
            opens_menu: matches!(
                self.action_for(&request.detail.id, &crate::config::ActionTrigger::Click),
                Some(
                    crate::config::PanelAction::OpenMenu(_)
                        | crate::config::PanelAction::ToggleMenu(_)
                )
            ),
            opens_provider,
            provider_summary,
            provider_switch,
            provider_level,
            key: format!("quick-settings:{}", request.detail.id.accessibility_key()),
        };
        let key = context.key.clone();
        if let Some(element) =
            module.render_bar_panel_with_style(state, request.detail.style, context)
        {
            return Some(element);
        }
        // Modules without a compact control show their detail as a named group.
        let summary = super::shell_accessibility::module_summary(
            module.kind(),
            request.detail.id.configured_name(),
            &module.accessible_values(state),
        );
        self.render_module_detail(request.detail).map(|detail| {
            canopa_ui::accessibility::semantic(
                canopa_ui::accessibility::Node::group(summary.label).key(key),
                detail,
            )
        })
    }

    pub(super) fn bar_panel_activation(
        &self,
        id: &ModuleId,
        window: iced::window::Id,
    ) -> Option<crate::modules::InteractionEvent> {
        let profile = self.interaction_profile_for(id);
        if !profile.primary_activation && !profile.secondary_activation {
            return None;
        }
        let state = self.states.get(id).unwrap_or(&ModuleState::Empty);
        self.get(id)
            .and_then(|module| module.bar_panel_activation(state, window))
    }

    pub(super) fn module_detail_preferred_size(
        &self,
        request: ModuleDetailSizeRequest<'_>,
    ) -> Option<crate::surface::panel::PanelPreferredSize> {
        let module = self.get(&request.id)?;
        let state = request
            .state_override
            .as_ref()
            .or_else(|| self.states.get(&request.id))
            .unwrap_or(&ModuleState::Empty);
        module.detail_preferred_size(state, request.style, request.session)
    }

    /// What an assistive technology reads for `id` shown with `state`.
    pub(super) fn accessible_values_for(
        &self,
        id: &ModuleId,
        state: &ModuleState,
    ) -> Vec<(&'static str, String)> {
        self.get(id)
            .map(|module| module.accessible_values(state))
            .unwrap_or_default()
    }

    pub(super) fn tooltip_values_for(&self, id: &ModuleId) -> Vec<(&'static str, String)> {
        let Some(module) = self.get(id) else {
            return Vec::new();
        };
        let state = self.states.get(id).unwrap_or(&ModuleState::Empty);
        module.tooltip_values(state)
    }

    #[cfg(test)]
    pub(super) fn iter(&self) -> impl Iterator<Item = &(Zone, Box<dyn Module>)> {
        self.store.iter()
    }

    #[cfg(test)]
    pub(super) fn contains_instance(&self, id: &ModuleId) -> bool {
        self.store.get(id).is_some()
    }

    #[cfg(test)]
    pub(super) fn module_ids(&self) -> Vec<ModuleId> {
        self.store.iter().map(|(_, module)| module.id()).collect()
    }

    #[cfg(test)]
    pub(super) fn first_id_by_kind(&self, kind: ModuleKind) -> Option<ModuleId> {
        self.store.ids_by_kind(kind).first().cloned()
    }

    pub(super) fn kind_for(&self, id: &ModuleId) -> Option<ModuleKind> {
        self.get(id).map(Module::kind)
    }

    pub(super) fn render_state_for(&self, id: &ModuleId) -> ModuleState {
        self.states.get(id).cloned().unwrap_or_default()
    }

    pub(super) fn insert_with_actions(
        &mut self,
        index: usize,
        item: (Zone, Box<dyn Module>),
        actions: ModuleActionsConfig,
        interactions: ModuleInteractionProfile,
    ) {
        let id = item.1.id();
        self.store.insert(index, item);
        if actions == ModuleActionsConfig::default() {
            self.actions.remove(&id);
        } else {
            self.actions.insert(id.clone(), actions);
        }
        self.interactions.insert(id, interactions);
    }

    pub(super) fn take_dynamic_children_for_parent(
        &mut self,
        parent_name: &str,
        child_kind: ModuleKind,
    ) -> Vec<(Zone, Box<dyn Module>)> {
        let mut indices: Vec<_> = self
            .store
            .iter()
            .enumerate()
            .filter(|(_, (_, module))| {
                if module.kind() != child_kind {
                    return false;
                }
                let id = module.id();
                id.parent_name() == Some(parent_name)
            })
            .map(|(index, _)| index)
            .collect();

        let mut removed = Vec::with_capacity(indices.len());
        indices.sort_unstable_by(|a, b| b.cmp(a));
        for index in indices {
            removed.push(self.store.remove(index));
        }
        removed.reverse();
        removed
    }

    pub(super) fn take_dynamic_children_by_id(
        &mut self,
        parent_name: &str,
        child_kind: ModuleKind,
    ) -> HashMap<ModuleId, Box<dyn Module>> {
        self.take_dynamic_children_for_parent(parent_name, child_kind)
            .into_iter()
            .map(|(_, module)| (module.id(), module))
            .collect()
    }

    pub(super) fn prune_metadata_to_retained_ids(&mut self) {
        let retained_ids: HashSet<_> = self.store.iter().map(|(_, module)| module.id()).collect();
        self.states.retain(|id, _| retained_ids.contains(id));
        self.actions.retain(|id, _| retained_ids.contains(id));
        self.interactions.retain(|id, _| retained_ids.contains(id));
    }

    /// The states of every module of a kind.
    pub(super) fn states_of_kind(&self, kind: ModuleKind) -> impl Iterator<Item = &ModuleState> {
        self.store
            .ids_by_kind(kind)
            .iter()
            .filter_map(|id| self.states.get(id))
    }

    pub(super) fn has_kind(&self, kind: ModuleKind) -> bool {
        !self.store.ids_by_kind(kind).is_empty()
    }

    pub(super) fn count_by_kind(&self, kind: ModuleKind) -> usize {
        self.store.ids_by_kind(kind).len()
    }

    pub(super) fn has_capability(&self, predicate: impl Fn(ModuleCapabilities) -> bool) -> bool {
        self.store
            .iter()
            .filter_map(|(_, module)| descriptor_for_kind(module.kind()))
            .any(|descriptor| predicate(descriptor.capabilities))
    }

    pub(super) fn module_subscriptions(&self) -> iced::Subscription<super::Message> {
        iced::Subscription::batch(self.store.iter().map(|(_, module)| {
            let id = module.id();
            module
                .subscription()
                .with((id.clone(), self.subscription_generation(&id)))
                .map(
                    |((id, generation), message)| super::Message::ConfiguredModule {
                        id,
                        generation,
                        message: Box::new(message),
                    },
                )
        }))
    }

    fn get(&self, id: &ModuleId) -> Option<&dyn Module> {
        self.store.get(id)
    }

    pub(super) fn data_source_dependents(
        &self,
        identity: crate::modules::data_source::ModuleDataSourceIdentity,
    ) -> Vec<crate::modules::ModuleId> {
        self.store
            .iter()
            .filter(|(_, module)| {
                module
                    .data_source()
                    .is_some_and(|source| source.data_source_identity() == identity)
            })
            .map(|(_, module)| module.id())
            .collect()
    }

    pub(super) fn has_data_source(
        &self,
        identity: crate::modules::data_source::ModuleDataSourceIdentity,
    ) -> bool {
        self.store.iter().any(|(_, module)| {
            module
                .data_source()
                .is_some_and(|source| source.data_source_identity() == identity)
        })
    }

    fn get_mut(&mut self, id: &ModuleId) -> Option<&mut (dyn Module + '_)> {
        self.store.get_mut(id)
    }

    pub(super) fn action_for(
        &self,
        id: &ModuleId,
        trigger: &crate::config::ActionTrigger,
    ) -> Option<&crate::config::PanelAction> {
        let actions = self.actions.get(id)?;
        actions.action_for(trigger)
    }

    pub(super) fn interaction_profile_for(&self, id: &ModuleId) -> ModuleInteractionProfile {
        // A descriptor describes intrinsic potential; a concrete instance must
        // actually expose its handler. Configured actions remain independent.
        let mut profile = self
            .get(id)
            .and_then(|module| module.interaction_handler())
            .and_then(|_| self.interactions.get(id))
            .copied()
            .unwrap_or_default();
        if self
            .action_for(id, &crate::config::ActionTrigger::Click)
            .is_some()
        {
            profile.primary_activation = true;
        }
        if self
            .action_for(id, &crate::config::ActionTrigger::RightClick)
            .is_some()
        {
            profile.secondary_activation = true;
        }
        use crate::config::ActionTrigger;
        profile.scroll |= [ActionTrigger::ScrollUp, ActionTrigger::ScrollDown]
            .iter()
            .any(|trigger| self.action_for(id, trigger).is_some());
        profile
    }

    pub(super) fn supports_keyboard_interaction(&self, id: &ModuleId) -> bool {
        let profile = self.interaction_profile_for(id);
        profile.primary_activation
            || profile.secondary_activation
            || profile.scroll
            || self.actions.get(id).is_some_and(|actions| {
                actions
                    .bindings
                    .iter()
                    .any(|binding| matches!(binding.trigger, crate::config::ActionTrigger::Key(_)))
            })
    }

    pub(super) fn supports_primary_activation(&self, id: &ModuleId) -> bool {
        self.interaction_profile_for(id).primary_activation
    }

    pub(super) fn supports_secondary_activation(&self, id: &ModuleId) -> bool {
        self.interaction_profile_for(id).secondary_activation
    }

    pub(super) fn supports_scroll_interaction(&self, id: &ModuleId) -> bool {
        self.interaction_profile_for(id).scroll
    }

    pub(super) fn module_owned_interaction(
        &self,
        id: &ModuleId,
        event: crate::modules::InteractionEvent,
        window: iced::window::Id,
    ) -> Option<super::Message> {
        self.get(id)
            .and_then(|module| module.interaction_handler())
            .and_then(|handler| handler.on_interaction_in_window(event, window))
    }

    pub(super) fn dynamic_module_runtime_snapshot(
        &self,
    ) -> super::dynamic_modules::DynamicModuleRuntimeSnapshot {
        let entries = self
            .store
            .iter()
            .enumerate()
            .map(|(order, (zone, module))| {
                let id = module.id();
                let parent = id.parent_name().map(ModuleId::new);
                super::dynamic_modules::DynamicModuleRuntimeSnapshotEntry::new(
                    order,
                    id.clone(),
                    module.kind(),
                    zone.clone(),
                    parent,
                    self.actions.get(&id).cloned().unwrap_or_default(),
                    self.dynamic_family_inputs.get(&id).cloned(),
                )
            })
            .collect();
        super::dynamic_modules::DynamicModuleRuntimeSnapshot::new(entries)
    }

    pub(super) fn configured_module_name_for_instance<'a>(&self, id: &'a ModuleId) -> &'a str {
        id.configured_name()
    }

    pub(super) fn expand_dynamic_module_layout(
        &self,
        placements: [(Zone, &[String]); 3],
    ) -> Vec<(Zone, ModuleId)> {
        self.store.expand_layout(placements)
    }
}

fn render_bar_form<'a>(
    module: &'a dyn Module,
    state: &ModuleState,
    request: &BarModuleRenderRequest<'_>,
) -> iced::Element<'a, super::Message> {
    if request.expanded {
        return module.render_panel_with_style(state, request.style);
    }

    module.render_bar(
        state,
        &crate::modules::render::BarRenderContext {
            window: request.window,
            edge: request.edge,
        },
        request.style,
    )
}

#[cfg(test)]
mod tests {
    use super::super::messages::{ModuleRuntimeEvent, TrayRuntimeEvent};
    use super::super::{App, Message};
    use crate::config::{Config, Edge, ModuleConfig, ModuleParams};
    use crate::dbus::sni::host::{ItemStatus, TrayEvent, TrayItem};
    use crate::modules::battery::BatteryEvent;
    use crate::modules::network::{NetworkConnectivity, NetworkEvent};
    use crate::modules::script::ScriptEvent;
    use crate::modules::volume::VolumeEvent;
    use crate::modules::{
        Module, ModuleEvent, ModuleId, ModuleInteractionProfile, ModuleKind, ModuleState, Zone,
        render::ModuleRender,
    };
    use crate::niri::NiriEvent;
    use zbus::zvariant::OwnedObjectPath;

    fn unique_tmp_path(name: &str) -> String {
        format!("/tmp/canopa-shell-{name}-{}", std::process::id())
    }

    fn wait_for_path(path: &str) -> bool {
        for _ in 0..50 {
            if std::path::Path::new(path).exists() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    fn make_config() -> Config {
        Config::default()
    }

    fn make_battery_app() -> App {
        use crate::config::{BatteryConfig, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "battery".into(),
                module_type: "battery".into(),
                params: ModuleParams::Battery(BatteryConfig {
                    critical_threshold: 15,
                    ..Default::default()
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["battery".into()];
        App::boot(config, vec![]).0
    }

    fn make_network_app() -> App {
        use crate::config::{ModuleConfig, ModuleParams, NetworkConfig};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "network".into(),
                module_type: "network".into(),
                params: ModuleParams::Network(NetworkConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["network".into()];
        App::boot(config, vec![]).0
    }

    fn make_volume_app() -> App {
        use crate::config::{ModuleConfig, ModuleParams, VolumeConfig};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "volume".into(),
                module_type: "volume".into(),
                params: ModuleParams::Volume(VolumeConfig {
                    step: 5,
                    ..Default::default()
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["volume".into()];
        App::boot(config, vec![]).0
    }

    fn make_workspace(idx: u8, is_focused: bool) -> niri_ipc::Workspace {
        niri_ipc::Workspace {
            id: idx as u64 + 1,
            idx,
            name: None,
            output: Some("eDP-1".to_string()),
            is_urgent: false,
            is_active: is_focused,
            is_focused,
            active_window_id: None,
        }
    }

    fn make_tray_config() -> Config {
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "tray".into(),
                module_type: "tray".into(),
                params: ModuleParams::Tray(crate::config::TrayConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["tray".into()];
        config.bars[0].edge = Edge::Bottom;
        config
    }

    fn tray_item(service: &str) -> TrayItem {
        TrayItem {
            service: service.into(),
            object_path: OwnedObjectPath::try_from("/StatusNotifierItem").unwrap(),
            icon: crate::dbus::sni::host::TrayIcon::Named("app".into()),
            status: ItemStatus::Active,
            item_is_menu: false,
            menu_path: None,
            tooltip: None,
        }
    }

    struct RuntimeQueryTestModule {
        id: ModuleId,
        rendered_states: std::sync::Arc<std::sync::Mutex<Vec<ModuleState>>>,
        detail_sessions: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
    }

    impl RuntimeQueryTestModule {
        fn new(
            id: &str,
            rendered_states: std::sync::Arc<std::sync::Mutex<Vec<ModuleState>>>,
            detail_sessions: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
        ) -> Self {
            Self {
                id: ModuleId::new(id),
                rendered_states,
                detail_sessions,
            }
        }
    }

    impl Module for RuntimeQueryTestModule {
        fn id(&self) -> ModuleId {
            self.id.clone()
        }

        fn kind(&self) -> ModuleKind {
            ModuleKind::Button
        }

        fn subscription(&self) -> iced::Subscription<Message> {
            iced::Subscription::none()
        }
    }

    impl ModuleRender for RuntimeQueryTestModule {
        fn render_collapsed_with_style(
            &self,
            state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            self.rendered_states.lock().unwrap().push(state.clone());
            iced::widget::text("").into()
        }

        fn render_panel_with_style(
            &self,
            state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            self.rendered_states.lock().unwrap().push(state.clone());
            iced::widget::text("").into()
        }

        fn render_detail_session_with_style(
            &self,
            state: &ModuleState,
            _bar_style: &crate::config::Style,
            _session: &crate::modules::ModuleDetailSession,
        ) -> Option<iced::Element<'_, Message>> {
            self.rendered_states.lock().unwrap().push(state.clone());
            self.detail_sessions.lock().unwrap().push(true);
            Some(iced::widget::text("").into())
        }

        fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
            let value = match state {
                ModuleState::Empty => "empty",
                ModuleState::Button(_) => "button",
                _ => "other",
            };
            vec![("state", value.into())]
        }
    }

    struct RenderPathTestModule {
        id: ModuleId,
        calls: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
        horizontal: bool,
        detail: bool,
        detail_session: bool,
    }

    impl RenderPathTestModule {
        fn new(id: &str, calls: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>) -> Self {
            Self {
                id: ModuleId::new(id),
                calls,
                horizontal: false,
                detail: false,
                detail_session: false,
            }
        }

        fn with_horizontal(mut self) -> Self {
            self.horizontal = true;
            self
        }

        fn with_detail(mut self) -> Self {
            self.detail = true;
            self
        }

        fn with_detail_session(mut self) -> Self {
            self.detail_session = true;
            self
        }

        fn record(&self, form: &'static str) -> iced::Element<'_, Message> {
            self.calls.lock().unwrap().push(form);
            iced::widget::text(form).into()
        }
    }

    impl ModuleRender for RenderPathTestModule {
        fn render_collapsed_with_style(
            &self,
            _state: &ModuleState,
            _style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            self.record("collapsed")
        }

        fn render_panel_with_style(
            &self,
            _state: &ModuleState,
            _style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            self.record("panel")
        }

        fn render_horizontal_with_style(
            &self,
            _state: &ModuleState,
            _style: &crate::config::Style,
        ) -> Option<iced::Element<'_, Message>> {
            self.horizontal.then(|| self.record("horizontal"))
        }

        fn render_detail_with_style(
            &self,
            _state: &ModuleState,
            _style: &crate::config::Style,
        ) -> Option<iced::Element<'_, Message>> {
            self.detail.then(|| self.record("detail"))
        }

        fn render_detail_session_with_style(
            &self,
            _state: &ModuleState,
            _style: &crate::config::Style,
            _session: &crate::modules::ModuleDetailSession,
        ) -> Option<iced::Element<'_, Message>> {
            self.detail_session.then(|| self.record("session"))
        }
    }

    impl Module for RenderPathTestModule {
        fn id(&self) -> ModuleId {
            self.id.clone()
        }

        fn kind(&self) -> ModuleKind {
            ModuleKind::Button
        }

        fn subscription(&self) -> iced::Subscription<Message> {
            iced::Subscription::none()
        }
    }

    struct ModuleOwnedInteractionTestModule {
        id: ModuleId,
    }

    impl ModuleOwnedInteractionTestModule {
        fn new(id: &str) -> Self {
            Self {
                id: ModuleId::new(id),
            }
        }
    }

    impl Module for ModuleOwnedInteractionTestModule {
        fn id(&self) -> ModuleId {
            self.id.clone()
        }

        fn kind(&self) -> ModuleKind {
            ModuleKind::Button
        }

        fn subscription(&self) -> iced::Subscription<Message> {
            iced::Subscription::none()
        }

        fn interaction_handler(
            &self,
        ) -> Option<&dyn crate::modules::interaction::ModuleInteractionHandler> {
            Some(self)
        }
    }

    impl crate::modules::interaction::ModuleInteractionHandler for ModuleOwnedInteractionTestModule {
        fn on_interaction(&self, event: crate::modules::InteractionEvent) -> Option<Message> {
            match event {
                crate::modules::InteractionEvent::ScrollUp => {
                    Some(Message::VolumeAdjust { step: 5, up: true })
                }
                _ => None,
            }
        }
    }

    impl ModuleRender for ModuleOwnedInteractionTestModule {
        fn render_collapsed_with_style(
            &self,
            _state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            iced::widget::text("").into()
        }

        fn render_panel_with_style(
            &self,
            _state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            iced::widget::text("").into()
        }
    }

    #[derive(Debug)]
    enum RuntimeDetailMessage {
        Add(u32),
        ClosePanel,
        RunCommand(String),
    }

    struct ModuleDetailRuntimeTestModule {
        id: ModuleId,
    }

    impl ModuleDetailRuntimeTestModule {
        fn new(id: &str) -> Self {
            Self {
                id: ModuleId::new(id),
            }
        }
    }

    impl Module for ModuleDetailRuntimeTestModule {
        fn id(&self) -> ModuleId {
            self.id.clone()
        }

        fn kind(&self) -> ModuleKind {
            ModuleKind::Button
        }

        fn subscription(&self) -> iced::Subscription<Message> {
            iced::Subscription::none()
        }

        fn module_detail(&self) -> Option<&dyn crate::modules::detail::ModuleDetailLifecycle> {
            Some(self)
        }

        fn module_detail_mut(
            &mut self,
        ) -> Option<&mut (dyn crate::modules::detail::ModuleDetailLifecycle + '_)> {
            Some(self)
        }
    }

    impl crate::modules::detail::ModuleDetailLifecycle for ModuleDetailRuntimeTestModule {
        fn create_module_detail_session(
            &self,
            _state: &ModuleState,
        ) -> Option<crate::modules::ModuleDetailSession> {
            Some(Box::new(0_u32))
        }

        fn update_module_detail_session(
            &mut self,
            session: &mut crate::modules::ModuleDetailSession,
            message: crate::modules::ModuleDetailMessage,
        ) -> crate::modules::ModuleDetailUpdate {
            let Some(message) = message.downcast_ref::<RuntimeDetailMessage>() else {
                return crate::modules::ModuleDetailUpdate::default();
            };
            match message {
                RuntimeDetailMessage::Add(amount) => {
                    if let Some(value) = session.downcast_mut::<u32>() {
                        *value += amount;
                    }
                    crate::modules::ModuleDetailUpdate::default()
                }
                RuntimeDetailMessage::ClosePanel => crate::modules::ModuleDetailUpdate {
                    effects: vec![crate::modules::ModuleDetailEffect::App(
                        crate::modules::ModuleDetailAppEffect::ClosePanel,
                    )],
                },
                RuntimeDetailMessage::RunCommand(command) => crate::modules::ModuleDetailUpdate {
                    effects: vec![crate::modules::ModuleDetailEffect::App(
                        crate::modules::ModuleDetailAppEffect::PanelAction(
                            crate::config::PanelAction::Command(
                                crate::config::ConfiguredCommand::shell_for_test(command.clone()),
                            ),
                        ),
                    )],
                },
            }
        }
    }

    impl ModuleRender for ModuleDetailRuntimeTestModule {
        fn render_collapsed_with_style(
            &self,
            _state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            iced::widget::text("").into()
        }

        fn render_panel_with_style(
            &self,
            _state: &ModuleState,
            _bar_style: &crate::config::Style,
        ) -> iced::Element<'_, Message> {
            iced::widget::text("").into()
        }
    }

    #[test]
    fn render_bar_module_uses_current_state_or_empty_fallback() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let button_id = ModuleId::new("button");
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states.clone(),
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let edge = Edge::Left;
        let request = super::BarModuleRenderRequest {
            id: button_id.clone(),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: false,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());
        runtime.set_state(
            button_id.clone(),
            ModuleState::Button(crate::modules::button::ButtonState),
        );
        let request = super::BarModuleRenderRequest {
            id: button_id.clone(),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: false,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());

        assert_eq!(
            *rendered_states.lock().unwrap(),
            vec![
                ModuleState::Empty,
                ModuleState::Button(crate::modules::button::ButtonState)
            ]
        );
    }

    #[test]
    fn bar_rendering_uses_collapsed_render_for_collapsed_vertical_bars() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone())),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let edge = Edge::Left;

        let request = super::BarModuleRenderRequest {
            id: ModuleId::new("button"),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: false,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["collapsed"]);
    }

    #[test]
    fn bar_rendering_uses_horizontal_render_when_provided() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone()).with_horizontal()),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let edge = Edge::Top;

        let request = super::BarModuleRenderRequest {
            id: ModuleId::new("button"),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: false,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["horizontal"]);
    }

    #[test]
    fn bar_rendering_falls_back_to_panel_when_horizontal_render_is_absent() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone())),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let edge = Edge::Top;

        let request = super::BarModuleRenderRequest {
            id: ModuleId::new("button"),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: false,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["panel"]);
    }

    #[test]
    fn expanded_bar_rendering_uses_panel_render() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone()).with_horizontal()),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let edge = Edge::Left;

        let request = super::BarModuleRenderRequest {
            id: ModuleId::new("button"),
            window: iced::window::Id::unique(),
            edge: &edge,
            expanded: true,
            style: &crate::config::Style::default(),
            state_override: None,
        };

        assert!(runtime.render_bar_module(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["panel"]);
    }

    #[test]
    fn module_detail_rendering_uses_detail_render_when_provided() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone()).with_detail()),
            crate::config::ModuleActionsConfig::default(),
        )]);

        let request = super::ModuleDetailRenderRequest {
            id: ModuleId::new("button"),
            style: &crate::config::Style::default(),
            session: None,
            state_override: None,
        };

        assert!(runtime.render_module_detail(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["detail"]);
    }

    #[test]
    fn module_detail_rendering_uses_session_render_when_provided() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(
                RenderPathTestModule::new("button", calls.clone())
                    .with_detail()
                    .with_detail_session(),
            ),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let session: crate::modules::ModuleDetailSession = Box::new(7_u32);

        let request = super::ModuleDetailRenderRequest {
            id: ModuleId::new("button"),
            style: &crate::config::Style::default(),
            session: Some(&session),
            state_override: None,
        };

        assert!(runtime.render_module_detail(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["session"]);
    }

    #[test]
    fn module_detail_rendering_falls_back_to_panel_render_when_detail_is_absent() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone())),
            crate::config::ModuleActionsConfig::default(),
        )]);

        let request = super::ModuleDetailRenderRequest {
            id: ModuleId::new("button"),
            style: &crate::config::Style::default(),
            session: None,
            state_override: None,
        };

        assert!(runtime.render_module_detail(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["panel"]);
    }

    #[test]
    fn module_detail_rendering_falls_back_from_session_to_detail_render() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RenderPathTestModule::new("button", calls.clone()).with_detail()),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let session: crate::modules::ModuleDetailSession = Box::new(7_u32);

        let request = super::ModuleDetailRenderRequest {
            id: ModuleId::new("button"),
            style: &crate::config::Style::default(),
            session: Some(&session),
            state_override: None,
        };

        assert!(runtime.render_module_detail(request).is_some());

        assert_eq!(*calls.lock().unwrap(), vec!["detail"]);
    }

    #[test]
    fn render_module_detail_uses_provided_detail_session() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions.clone(),
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let button_id = ModuleId::new("button");
        let session: crate::modules::ModuleDetailSession = Box::new(7_u32);
        let request = super::ModuleDetailRenderRequest {
            id: button_id,
            style: &crate::config::Style::default(),
            session: Some(&session),
            state_override: None,
        };

        assert!(runtime.render_module_detail(request).is_some());

        assert_eq!(*detail_sessions.lock().unwrap(), vec![true]);
    }

    #[test]
    fn tooltip_values_for_delegates_with_current_state_and_empty_missing_outcome() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let button_id = ModuleId::new("button");

        assert_eq!(
            runtime.tooltip_values_for(&button_id),
            vec![("state", "empty".into())]
        );

        runtime.set_state(
            button_id.clone(),
            ModuleState::Button(crate::modules::button::ButtonState),
        );

        assert_eq!(
            runtime.tooltip_values_for(&button_id),
            vec![("state", "button".into())]
        );
        assert!(
            runtime
                .tooltip_values_for(&ModuleId::new("missing"))
                .is_empty()
        );
    }

    #[test]
    fn module_runtime_reports_module_kind_presence() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);

        assert!(runtime.has_kind(ModuleKind::Button));
        assert!(!runtime.has_kind(ModuleKind::Clock));
    }

    #[test]
    fn module_runtime_reports_module_capabilities() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);

        assert!(!runtime.has_capability(|capabilities| capabilities.needs_niri));
    }

    #[test]
    fn module_runtime_applies_module_state_intent() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let state = ModuleState::Button(crate::modules::button::ButtonState);

        let effects = runtime.handle(super::ModuleRuntimeIntent::ApplyModuleState {
            id: ModuleId::new("button"),
            state: state.clone(),
        });

        assert!(effects.is_empty());
        assert_eq!(runtime.state(&ModuleId::new("button")), Some(&state));
    }

    #[test]
    fn module_runtime_applies_state_to_kind_intent() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![
            (
                Zone::Start,
                Box::new(RuntimeQueryTestModule::new(
                    "button-left",
                    rendered_states.clone(),
                    detail_sessions.clone(),
                )),
                crate::config::ModuleActionsConfig::default(),
            ),
            (
                Zone::End,
                Box::new(RuntimeQueryTestModule::new(
                    "button-right",
                    rendered_states,
                    detail_sessions,
                )),
                crate::config::ModuleActionsConfig::default(),
            ),
        ]);
        let state = ModuleState::Button(crate::modules::button::ButtonState);

        let effects = runtime.handle(super::ModuleRuntimeIntent::ApplyStateToKind {
            kind: ModuleKind::Button,
            state: state.clone(),
        });

        assert!(effects.is_empty());
        assert_eq!(runtime.state(&ModuleId::new("button-left")), Some(&state));
        assert_eq!(runtime.state(&ModuleId::new("button-right")), Some(&state));
    }

    #[test]
    fn configured_module_name_for_instance_resolves_configured_and_dynamic_children() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let tray_child =
            crate::modules::tray::TrayIconModule::new(tray_item("org.test"), "tray".into());
        let tray_child_id = tray_child.id();
        runtime.insert_with_actions(
            runtime.len(),
            (Zone::End, Box::new(tray_child)),
            crate::config::ModuleActionsConfig::default(),
            ModuleInteractionProfile::PRIMARY_AND_SECONDARY,
        );
        let workspace_child = crate::modules::workspaces::WorkspaceItemModule::new(
            make_workspace(0, true),
            crate::config::WorkspacesConfig::default(),
            "workspaces".into(),
        );
        let workspace_child_id = workspace_child.id();
        runtime.insert_with_actions(
            runtime.len(),
            (Zone::Start, Box::new(workspace_child)),
            crate::config::ModuleActionsConfig::default(),
            ModuleInteractionProfile::PRIMARY_AND_SECONDARY,
        );

        assert_eq!(
            runtime.configured_module_name_for_instance(&ModuleId::new("button")),
            "button"
        );
        assert_eq!(
            runtime.configured_module_name_for_instance(&tray_child_id),
            "tray"
        );
        assert_eq!(
            runtime.configured_module_name_for_instance(&workspace_child_id),
            "workspaces"
        );
    }

    #[test]
    fn expand_dynamic_module_layout_expands_parent_placements_to_children() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "tray",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let tray_child =
            crate::modules::tray::TrayIconModule::new(tray_item("org.test"), "tray".into());
        let tray_child_id = tray_child.id();
        runtime.insert_with_actions(
            runtime.len(),
            (Zone::Start, Box::new(tray_child)),
            crate::config::ModuleActionsConfig::default(),
            ModuleInteractionProfile::PRIMARY_AND_SECONDARY,
        );
        let start = vec!["tray".to_string(), "missing".to_string()];
        let center = Vec::new();
        // Only configured names address placements; a formatted child label is not one.
        let end = vec!["tray".to_string(), "tray:org.test".to_string()];

        let layout = runtime.expand_dynamic_module_layout([
            (Zone::Start, start.as_slice()),
            (Zone::Center, center.as_slice()),
            (Zone::End, end.as_slice()),
        ]);

        assert_eq!(
            layout,
            vec![
                (Zone::Start, tray_child_id.clone()),
                (Zone::End, tray_child_id),
            ]
        );
    }

    #[test]
    fn applying_data_source_state_updates_dependent_module_instances_only() {
        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "battery-main".into(),
                    module_type: "battery".into(),
                    params: ModuleParams::Battery(crate::config::BatteryConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "battery-side".into(),
                    module_type: "battery".into(),
                    params: ModuleParams::Battery(crate::config::BatteryConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "clock".into(),
                    module_type: "clock".into(),
                    params: ModuleParams::Clock(crate::config::ClockConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Config::default()
        };
        config.bars[0].modules.end =
            vec!["battery-main".into(), "battery-side".into(), "clock".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let clock_state = ModuleState::Clock(crate::modules::clock::ClockState {
            time: "12:00".into(),
            date: "Fri".into(),
        });
        app.modules
            .set_state(ModuleId::new("clock"), clock_state.clone());

        let effects = app
            .modules
            .handle(super::ModuleRuntimeIntent::ApplyDataSourceState(
                crate::modules::data_source::ModuleDataSourceState::Battery(
                    crate::modules::data_source::BatteryReading {
                        percentage: 67.0,
                        power_state: crate::modules::battery::BatteryPowerState::Charging,
                        present: true,
                        ..Default::default()
                    },
                ),
            ));

        assert!(effects.is_empty());
        for id in ["battery-main", "battery-side"] {
            let Some(ModuleState::Battery(state)) = app.modules.state(&ModuleId::new(id)) else {
                panic!("expected battery state for {id}");
            };
            assert!((state.percentage - 67.0).abs() < 0.001);
            assert!(state.power_state.is_charging());
        }
        assert_eq!(
            app.modules.state(&ModuleId::new("clock")),
            Some(&clock_state)
        );
    }

    #[test]
    fn marking_data_source_unavailable_updates_dependent_module_instances_only() {
        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "battery".into(),
                    module_type: "battery".into(),
                    params: ModuleParams::Battery(crate::config::BatteryConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "clock".into(),
                    module_type: "clock".into(),
                    params: ModuleParams::Clock(crate::config::ClockConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["battery".into(), "clock".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let clock_state = ModuleState::Clock(crate::modules::clock::ClockState {
            time: "12:00".into(),
            date: "Fri".into(),
        });
        app.modules
            .set_state(ModuleId::new("clock"), clock_state.clone());

        let effects = app
            .modules
            .handle(super::ModuleRuntimeIntent::MarkDataSourceUnavailable(
                crate::modules::data_source::ModuleDataSourceIdentity::Battery,
            ));

        assert!(effects.is_empty());
        assert!(matches!(
            app.modules.state(&ModuleId::new("battery")),
            Some(ModuleState::Unavailable)
        ));
        assert_eq!(
            app.modules.state(&ModuleId::new("clock")),
            Some(&clock_state)
        );
    }

    #[test]
    fn configured_click_interaction_returns_panel_action_effect() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig {
                bindings: vec![crate::config::ActionBinding {
                    trigger: crate::config::ActionTrigger::Click,
                    action: crate::config::PanelAction::Command(
                        crate::config::ConfiguredCommand::shell_for_test("notify-send test"),
                    ),
                }],
            },
        )]);
        let origin_window = iced::window::Id::unique();

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleInteraction {
            id: ModuleId::new("button"),
            event: crate::modules::InteractionEvent::Clicked,
            origin_window,
        });

        let [
            super::ModuleRuntimeEffect::RunPanelAction {
                origin_window: actual_window,
                origin,
                action,
            },
        ] = effects.as_slice()
        else {
            panic!("expected RunPanelAction effect, got {effects:?}");
        };
        assert_eq!(*actual_window, origin_window);
        assert_eq!(
            origin,
            &crate::surface::panel::PanelOrigin::Module(ModuleId::new("button"))
        );
        assert_eq!(
            action,
            &crate::config::PanelAction::Command(crate::config::ConfiguredCommand::shell_for_test(
                "notify-send test",
            ))
        );
    }

    #[test]
    fn configured_anchor_action_returns_anchor_request_effect() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig {
                bindings: vec![crate::config::ActionBinding {
                    trigger: crate::config::ActionTrigger::Click,
                    action: crate::config::PanelAction::OpenPanel,
                }],
            },
        )]);
        let origin_window = iced::window::Id::unique();

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleInteraction {
            id: ModuleId::new("button"),
            event: crate::modules::InteractionEvent::Clicked,
            origin_window,
        });

        let [
            super::ModuleRuntimeEffect::RequestActionAnchor {
                origin_window: actual_window,
                module,
                action,
            },
        ] = effects.as_slice()
        else {
            panic!("expected RequestActionAnchor effect, got {effects:?}");
        };
        assert_eq!(*actual_window, origin_window);
        assert_eq!(module, &ModuleId::new("button"));
        assert_eq!(action, &crate::config::PanelAction::OpenPanel);
    }

    #[test]
    fn module_owned_interaction_returns_emit_message_effect() {
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(ModuleOwnedInteractionTestModule::new("button")),
            crate::config::ModuleActionsConfig::default(),
        )]);

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleInteraction {
            id: ModuleId::new("button"),
            event: crate::modules::InteractionEvent::ScrollUp,
            origin_window: iced::window::Id::unique(),
        });

        let [super::ModuleRuntimeEffect::EmitMessage(Message::VolumeAdjust { step, up })] =
            effects.as_slice()
        else {
            panic!("expected EmitMessage effect, got {effects:?}");
        };
        assert_eq!((*step, *up), (5, true));
    }

    #[test]
    fn unsupported_interaction_returns_no_effects() {
        let rendered_states = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let detail_sessions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Start,
            Box::new(RuntimeQueryTestModule::new(
                "button",
                rendered_states,
                detail_sessions,
            )),
            crate::config::ModuleActionsConfig::default(),
        )]);

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleInteraction {
            id: ModuleId::new("button"),
            event: crate::modules::InteractionEvent::ScrollDown,
            origin_window: iced::window::Id::unique(),
        });

        assert!(effects.is_empty());
    }

    #[test]
    fn module_runtime_creates_and_updates_module_detail_sessions() {
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Center,
            Box::new(ModuleDetailRuntimeTestModule::new("detail")),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let detail_id = ModuleId::new("detail");
        let mut session = runtime
            .create_module_detail_session(&detail_id)
            .expect("detail session");

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleDetailUpdate {
            target: detail_id.clone(),
            session: &mut session,
            message: crate::modules::ModuleDetailMessage::new(RuntimeDetailMessage::Add(7)),
        });

        assert!(effects.is_empty());
        assert_eq!(session.downcast_ref::<u32>(), Some(&7));
        assert!(
            runtime
                .create_module_detail_session(&ModuleId::new("missing"))
                .is_none()
        );
    }

    #[test]
    fn module_detail_update_maps_app_effects_to_runtime_effects() {
        let mut runtime = super::ModuleRuntime::from_modules_with_actions(vec![(
            Zone::Center,
            Box::new(ModuleDetailRuntimeTestModule::new("detail")),
            crate::config::ModuleActionsConfig::default(),
        )]);
        let detail_id = ModuleId::new("detail");
        let mut session = runtime
            .create_module_detail_session(&detail_id)
            .expect("detail session");

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleDetailUpdate {
            target: detail_id.clone(),
            session: &mut session,
            message: crate::modules::ModuleDetailMessage::new(RuntimeDetailMessage::ClosePanel),
        });
        let [super::ModuleRuntimeEffect::CloseActivePanel] = effects.as_slice() else {
            panic!("expected CloseActivePanel, got {effects:?}");
        };

        let effects = runtime.handle(super::ModuleRuntimeIntent::ModuleDetailUpdate {
            target: detail_id,
            session: &mut session,
            message: crate::modules::ModuleDetailMessage::new(RuntimeDetailMessage::RunCommand(
                "notify-send detail".into(),
            )),
        });
        let [super::ModuleRuntimeEffect::RequestForegroundPanelAction { action }] =
            effects.as_slice()
        else {
            panic!("expected RequestForegroundPanelAction, got {effects:?}");
        };
        assert_eq!(
            action,
            &crate::config::PanelAction::Command(crate::config::ConfiguredCommand::shell_for_test(
                "notify-send detail",
            ))
        );
    }

    #[test]
    fn applying_dynamic_reconciliation_plan_inserts_workspace_children() {
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "workspaces".into(),
                module_type: "workspaces".into(),
                params: ModuleParams::Workspaces(crate::config::WorkspacesConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Config::default()
        };
        config.bars[0].modules.start = vec!["workspaces".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let snapshot = app.modules.dynamic_module_runtime_snapshot();
        let plan = super::super::dynamic_modules::workspace_reconciliation_plan(
            &snapshot,
            &[make_workspace(0, true)],
        );

        let effects = app
            .modules
            .handle(super::ModuleRuntimeIntent::ApplyDynamicModuleReconciliation(plan));

        assert!(effects.is_empty());
        assert!(
            app.modules
                .iter()
                .any(|(_, module)| module.id() == ModuleId::workspace("workspaces", 1))
        );
    }

    #[test]
    fn applying_dynamic_reconciliation_plan_returns_stale_child_cleanup_effect() {
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "workspaces".into(),
                module_type: "workspaces".into(),
                params: ModuleParams::Workspaces(crate::config::WorkspacesConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Config::default()
        };
        config.bars[0].modules.start = vec!["workspaces".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let snapshot = app.modules.dynamic_module_runtime_snapshot();
        let plan = super::super::dynamic_modules::workspace_reconciliation_plan(
            &snapshot,
            &[make_workspace(0, true)],
        );
        assert!(
            app.modules
                .handle(super::ModuleRuntimeIntent::ApplyDynamicModuleReconciliation(plan),)
                .is_empty()
        );

        let snapshot = app.modules.dynamic_module_runtime_snapshot();
        let plan = super::super::dynamic_modules::workspace_reconciliation_plan(&snapshot, &[]);

        let effects = app
            .modules
            .handle(super::ModuleRuntimeIntent::ApplyDynamicModuleReconciliation(plan));

        let [super::ModuleRuntimeEffect::ClearSurfaceModuleRefs(ids)] = effects.as_slice() else {
            panic!("expected ClearSurfaceModuleRefs, got {effects:?}");
        };
        assert_eq!(ids, &vec![ModuleId::workspace("workspaces", 1)]);
        assert!(
            app.modules
                .get(&ModuleId::workspace("workspaces", 1))
                .is_none()
        );
    }

    #[test]
    fn wrapped_script_output_updates_runtime_state() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let id = ModuleId::new("script");

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Module(
            id.clone(),
            ModuleEvent::Script(ScriptEvent::Updated(crate::modules::script::ScriptState {
                text: "hello".into(),
                ..Default::default()
            })),
        )));

        match app.modules.state(&id) {
            Some(ModuleState::Script(s)) => assert_eq!(s.text, "hello"),
            other => panic!("expected Script state, got {:?}", other),
        }
    }

    #[test]
    fn boot_modules_empty_with_no_module_config() {
        let (app, _) = App::boot(make_config(), vec![]);
        assert_eq!(app.modules.len(), 0);
    }

    #[test]
    fn module_runtime_applies_data_source_outcomes() {
        let mut app = make_battery_app();

        app.modules.apply_outcomes(vec![(
            ModuleId::new("battery"),
            crate::modules::data_source::ModuleInstanceOutcome::Visible(ModuleState::Battery(
                crate::modules::battery::BatteryState {
                    percentage: 91.0,
                    power_state: crate::modules::battery::BatteryPowerState::Discharging,
                    present: true,
                    ..Default::default()
                },
            )),
        )]);

        match app.modules.state(&ModuleId::new("battery")) {
            Some(ModuleState::Battery(state)) => {
                assert!((state.percentage - 91.0).abs() < 0.001);
                assert!(!state.power_state.is_charging());
            }
            other => panic!("expected battery state, got {other:?}"),
        }

        app.modules.apply_outcomes(vec![(
            ModuleId::new("battery"),
            crate::modules::data_source::ModuleInstanceOutcome::Unavailable,
        )]);

        assert!(matches!(
            app.modules.state(&ModuleId::new("battery")),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn battery_state_updates_all_battery_instances() {
        use crate::config::{BatteryConfig, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "battery".into(),
                    module_type: "battery".into(),
                    params: ModuleParams::Battery(BatteryConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "battery2".into(),
                    module_type: "battery".into(),
                    params: ModuleParams::Battery(BatteryConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["battery".into(), "battery2".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::StateChanged(crate::modules::battery::BatteryState {
                percentage: 42.0,
                power_state: crate::modules::battery::BatteryPowerState::Discharging,
                present: true,
                ..Default::default()
            }),
        )));

        for id in ["battery", "battery2"] {
            let Some(ModuleState::Battery(state)) = app.modules.state(&ModuleId::new(id)) else {
                panic!("expected battery state for {id}");
            };
            assert_eq!(state.percentage, 42.0);
            assert!(!state.power_state.is_charging());
        }
    }

    #[test]
    fn undeclared_known_type_in_bar_modules_uses_defaults() {
        let mut config = Config::default();
        config.bars[0].modules.end = vec!["clock".into()];
        let (app, _) = App::boot(config, vec![]);
        assert_eq!(app.modules.len(), 1);
    }

    #[test]
    fn undeclared_unknown_name_in_bar_modules_is_configuration_error() {
        let mut config = Config::default();
        config.bars[0].modules.end = vec!["my-script".into()];
        let err = crate::config::validate(&config).unwrap_err();
        assert!(err.to_string().contains("unknown module"), "got: {err}");
    }

    #[test]
    fn clock_module_instantiated_from_registry() {
        use crate::config::{ClockConfig, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::Clock(ClockConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["clock".into()];
        let (app, _) = App::boot(config, vec![]);
        assert_eq!(app.modules.len(), 1);
    }

    #[test]
    fn script_module_instantiated_from_registry() {
        use crate::config::{ModuleConfig, ModuleParams, ScriptConfig};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "script".into(),
                module_type: "script".into(),
                params: ModuleParams::Script(ScriptConfig {
                    command: crate::config::ConfiguredCommand::shell_for_test("echo hi"),
                    mode: crate::config::ScriptMode::Polled { interval: 5 },
                    format: crate::config::FormatConfig::default(),
                    content_rotation: crate::config::ContentRotation::None,
                    tooltip: crate::config::TooltipSetting::Default,
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["script".into()];
        let (app, _) = App::boot(config, vec![]);
        assert_eq!(app.modules.len(), 1);
    }

    #[test]
    fn script_output_event_updates_state() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let id = ModuleId::new("script");
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Module(
            id.clone(),
            ModuleEvent::Script(ScriptEvent::Updated(crate::modules::script::ScriptState {
                text: "hello".into(),
                ..Default::default()
            })),
        )));
        match app.modules.state(&id) {
            Some(ModuleState::Script(s)) => assert_eq!(s.text, "hello"),
            other => panic!("expected Script state, got {:?}", other),
        }
    }

    #[test]
    fn repeated_clock_tick_keeps_existing_state() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let id = ModuleId::new("clock");
        let first = ModuleState::Clock(crate::modules::clock::ClockState {
            time: "10:00".into(),
            date: "Sat".into(),
        });
        app.modules.set_state(id.clone(), first.clone());

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Module(
            id.clone(),
            ModuleEvent::Clock(crate::modules::clock::ClockEvent::Tick {
                time: "10:00".into(),
                date: "Sat".into(),
            }),
        )));

        assert_eq!(app.modules.state(&id), Some(&first));
    }

    #[test]
    fn repeated_volume_state_keeps_existing_state() {
        use crate::config::{ModuleConfig, ModuleParams, VolumeConfig};

        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "volume".into(),
                module_type: "volume".into(),
                params: ModuleParams::Volume(VolumeConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["volume".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let id = ModuleId::new("volume");
        let first = ModuleState::Volume(crate::modules::volume::VolumeState {
            volume: 55.0,
            muted: false,
        });
        app.modules.set_state(id.clone(), first.clone());

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Volume(
            crate::modules::volume::VolumeEvent::StateChanged {
                volume: 55.0,
                muted: false,
            },
        )));

        assert_eq!(app.modules.state(&id), Some(&first));
    }

    #[test]
    fn button_module_instantiated_from_registry() {
        use crate::config::{ButtonConfig, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "button".into(),
                module_type: "button".into(),
                params: ModuleParams::Button(ButtonConfig {
                    label: "Launch".into(),
                    icon: ">".into(),
                    format: crate::config::FormatConfig::default(),
                    content_rotation: crate::config::ContentRotation::None,
                    tooltip: crate::config::TooltipSetting::Default,
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["button".into()];
        let (app, _) = App::boot(config, vec![]);
        assert_eq!(app.modules.len(), 1);
    }

    #[test]
    fn button_ready_event_updates_state() {
        use crate::modules::button::ButtonEvent;

        let (mut app, _) = App::boot(make_config(), vec![]);
        let id = ModuleId::new("button");
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Module(
            id.clone(),
            ModuleEvent::Button(ButtonEvent::Ready),
        )));
        match app.modules.state(&id) {
            Some(ModuleState::Button(_)) => {}
            other => panic!("expected Button state, got {:?}", other),
        }
    }

    #[test]
    fn module_click_no_match_does_not_panic() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = iced::window::Id::unique();
        let id = ModuleId::new("nonexistent");
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::ModuleClick(id, wid)));
    }

    #[test]
    fn module_actions_click_runs_configured_command() {
        use crate::config::{ButtonConfig, ModuleActionsConfig, ModuleConfig, ModuleParams};

        let action_path = unique_tmp_path("action-click");
        let _ = std::fs::remove_file(&action_path);

        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "button".into(),
                module_type: "button".into(),
                params: ModuleParams::Button(ButtonConfig {
                    label: "Launch".into(),
                    icon: ">".into(),
                    format: crate::config::FormatConfig::default(),
                    content_rotation: crate::config::ContentRotation::None,
                    tooltip: crate::config::TooltipSetting::Default,
                }),
                actions: ModuleActionsConfig {
                    bindings: vec![crate::config::ActionBinding {
                        trigger: crate::config::ActionTrigger::Click,
                        action: crate::config::PanelAction::Command(
                            crate::config::ConfiguredCommand::shell_for_test(format!(
                                "printf action >{action_path}"
                            )),
                        ),
                    }],
                },
            }],
            ..Default::default()
        };
        config.bars[0].modules.start = vec!["button".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::ModuleClick(
            ModuleId::new("button"),
            iced::window::Id::unique(),
        )));

        assert!(
            wait_for_path(&action_path),
            "configured click action should create {action_path}"
        );
        let _ = std::fs::remove_file(&action_path);
    }

    #[test]
    fn module_actions_right_click_runs_configured_command() {
        use crate::config::{ClockConfig, ModuleActionsConfig, ModuleConfig, ModuleParams};

        let action_path = unique_tmp_path("action-right-click");
        let _ = std::fs::remove_file(&action_path);

        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::Clock(ClockConfig::default()),
                actions: ModuleActionsConfig {
                    bindings: vec![crate::config::ActionBinding {
                        trigger: crate::config::ActionTrigger::RightClick,
                        action: crate::config::PanelAction::Command(
                            crate::config::ConfiguredCommand::shell_for_test(format!(
                                "printf right >{action_path}"
                            )),
                        ),
                    }],
                },
            }],
            ..Default::default()
        };
        config.bars[0].modules.start = vec!["clock".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::ModuleRightClick(
            ModuleId::new("clock"),
            iced::window::Id::unique(),
        )));

        assert!(
            wait_for_path(&action_path),
            "configured right-click action should create {action_path}"
        );
        let _ = std::fs::remove_file(&action_path);
    }

    #[test]
    fn module_actions_command_uses_configured_command_timeout() {
        use crate::config::{ClockConfig, ModuleActionsConfig, ModuleConfig, ModuleParams};

        let action_path = unique_tmp_path("action-timeout");
        let _ = std::fs::remove_file(&action_path);

        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::Clock(ClockConfig::default()),
                actions: ModuleActionsConfig {
                    bindings: vec![crate::config::ActionBinding {
                        trigger: crate::config::ActionTrigger::Click,
                        action: crate::config::PanelAction::Command(
                            crate::config::ConfiguredCommand::argv_with_timeout_for_test(
                                "sh",
                                vec!["-c".into(), format!("sleep 1; printf late >{action_path}")],
                                50,
                            ),
                        ),
                    }],
                },
            }],
            ..Default::default()
        };
        config.bars[0].modules.start = vec!["clock".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::ModuleClick(
            ModuleId::new("clock"),
            iced::window::Id::unique(),
        )));

        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(
            !std::path::Path::new(&action_path).exists(),
            "configured command should be killed before writing {action_path}"
        );
    }

    #[test]
    fn script_failed_event_marks_module_unavailable_for_that_refresh() {
        use crate::config::{ModuleConfig, ModuleParams, ScriptConfig};

        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "script".into(),
                module_type: "script".into(),
                params: ModuleParams::Script(ScriptConfig {
                    command: crate::config::ConfiguredCommand::shell_for_test("echo hi"),
                    mode: crate::config::ScriptMode::Polled { interval: 5 },
                    format: crate::config::FormatConfig::default(),
                    content_rotation: crate::config::ContentRotation::None,
                    tooltip: crate::config::TooltipSetting::Default,
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.end = vec!["script".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let id = ModuleId::new("script");
        app.modules.set_state(
            id.clone(),
            ModuleState::Script(crate::modules::script::ScriptState {
                text: "prev".into(),
                ..Default::default()
            }),
        );

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Module(
            id.clone(),
            ModuleEvent::Script(ScriptEvent::Failed),
        )));

        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn battery_state_changed_updates_module() {
        let mut app = make_battery_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::StateChanged(crate::modules::battery::BatteryState {
                percentage: 72.0,
                power_state: crate::modules::battery::BatteryPowerState::Discharging,
                present: true,
                ..Default::default()
            }),
        )));
        let id = ModuleId::new("battery");
        match app.modules.state(&id) {
            Some(ModuleState::Battery(s)) => {
                assert!((s.percentage - 72.0).abs() < 0.001);
                assert!(!s.power_state.is_charging());
            }
            other => panic!("expected Battery state, got {:?}", other),
        }
    }

    #[test]
    fn missing_system_bus_immediately_invalidates_populated_battery_state() {
        let mut app = make_battery_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::StateChanged(crate::modules::battery::BatteryState {
                percentage: 72.0,
                power_state: crate::modules::battery::BatteryPowerState::Discharging,
                present: true,
                ..Default::default()
            }),
        )));
        assert!(matches!(
            app.modules.state(&ModuleId::new("battery")),
            Some(ModuleState::Battery(_))
        ));
        let _ = app.update(Message::DbusReady(crate::dbus::DbusConnections::default()));
        assert!(matches!(
            app.modules.state(&ModuleId::new("battery")),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn battery_unavailable_marks_module_unavailable() {
        let mut app = make_battery_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::Unavailable,
        )));
        let id = ModuleId::new("battery");
        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn battery_source_recovers_after_unavailable_event() {
        let mut app = make_battery_app();

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::Unavailable,
        )));
        assert!(matches!(
            app.modules.state(&ModuleId::new("battery")),
            Some(ModuleState::Unavailable)
        ));

        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::StateChanged(crate::modules::battery::BatteryState {
                percentage: 74.0,
                power_state: crate::modules::battery::BatteryPowerState::Charging,
                present: true,
                ..Default::default()
            }),
        )));

        match app.modules.state(&ModuleId::new("battery")) {
            Some(ModuleState::Battery(state)) => {
                assert!((state.percentage - 74.0).abs() < 0.001);
                assert!(state.power_state.is_charging());
            }
            other => panic!("expected recovered battery state, got {other:?}"),
        }
    }

    #[test]
    fn battery_state_not_updated_without_battery_module() {
        let (mut app, _) = App::boot(Config::default(), vec![]);
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Battery(
            BatteryEvent::StateChanged(crate::modules::battery::BatteryState {
                percentage: 50.0,
                power_state: crate::modules::battery::BatteryPowerState::Charging,
                present: true,
                ..Default::default()
            }),
        )));
        let id = ModuleId::new("battery");
        assert!(app.modules.state(&id).is_none());
    }

    #[test]
    fn network_state_changed_updates_module() {
        let mut app = make_network_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Network(
            NetworkEvent::StateChanged(crate::modules::network::NetworkState {
                connectivity: NetworkConnectivity::Full,
                label: Some("Home".into()),
                ..Default::default()
            }),
        )));
        let id = ModuleId::new("network");
        match app.modules.state(&id) {
            Some(ModuleState::Network(s)) => {
                assert_eq!(s.connectivity, NetworkConnectivity::Full);
                assert_eq!(s.label.as_deref(), Some("Home"));
            }
            other => panic!("expected Network state, got {:?}", other),
        }
    }

    #[test]
    fn network_unavailable_marks_module_unavailable() {
        let mut app = make_network_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Network(
            NetworkEvent::Unavailable,
        )));
        let id = ModuleId::new("network");
        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn network_state_not_updated_without_network_module() {
        let (mut app, _) = App::boot(Config::default(), vec![]);
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Network(
            NetworkEvent::StateChanged(crate::modules::network::NetworkState {
                connectivity: NetworkConnectivity::Full,
                ..Default::default()
            }),
        )));
        let id = ModuleId::new("network");
        assert!(app.modules.state(&id).is_none());
    }

    #[test]
    fn volume_state_changed_updates_module() {
        let mut app = make_volume_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Volume(
            VolumeEvent::StateChanged {
                volume: 60.0,
                muted: false,
            },
        )));
        let id = ModuleId::new("volume");
        match app.modules.state(&id) {
            Some(ModuleState::Volume(s)) => {
                assert!((s.volume - 60.0).abs() < 0.001);
                assert!(!s.muted);
            }
            other => panic!("expected Volume state, got {:?}", other),
        }
    }

    #[test]
    fn volume_unavailable_marks_module_unavailable() {
        let mut app = make_volume_app();
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Volume(
            VolumeEvent::Unavailable,
        )));
        let id = ModuleId::new("volume");
        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn volume_state_not_updated_without_volume_module() {
        let (mut app, _) = App::boot(Config::default(), vec![]);
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Volume(
            VolumeEvent::StateChanged {
                volume: 50.0,
                muted: false,
            },
        )));
        let id = ModuleId::new("volume");
        assert!(app.modules.state(&id).is_none());
    }

    #[test]
    fn workspace_rebuild_handles_multiple_placeholders_after_existing_items() {
        use crate::config::WorkspacesConfig;

        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "workspaces-left".into(),
                    module_type: "workspaces".into(),
                    params: ModuleParams::Workspaces(WorkspacesConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "workspaces-right".into(),
                    module_type: "workspaces".into(),
                    params: ModuleParams::Workspaces(WorkspacesConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Config::default()
        };
        config.bars[0].modules.start = vec!["workspaces-left".into(), "workspaces-right".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let first = vec![make_workspace(0, true), make_workspace(1, false)];
        let second = vec![make_workspace(0, false), make_workspace(1, true)];

        for workspaces in [first, second] {
            let snapshot = crate::wayland_windows::Snapshot::niri(workspaces, vec![]);
            let _ = app.update(Message::Niri(NiriEvent::Snapshot(snapshot)));
        }

        let layout: Vec<(ModuleKind, String)> = app
            .modules
            .iter()
            .map(|(_, m)| {
                let id = m.id();
                (
                    m.kind(),
                    app.modules
                        .configured_module_name_for_instance(&id)
                        .to_owned(),
                )
            })
            .collect();
        assert_eq!(
            layout,
            vec![
                (ModuleKind::Workspaces, "workspaces-left".into()),
                (ModuleKind::WorkspaceItem, "workspaces-left".into()),
                (ModuleKind::WorkspaceItem, "workspaces-left".into()),
                (ModuleKind::Workspaces, "workspaces-right".into()),
                (ModuleKind::WorkspaceItem, "workspaces-right".into()),
                (ModuleKind::WorkspaceItem, "workspaces-right".into()),
            ]
        );
    }

    #[test]
    fn tray_snapshot_removes_existing_tray_icons_before_insert() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);

        app.modules.insert_with_actions(
            app.modules.len(),
            (
                Zone::End,
                Box::new(crate::modules::tray::TrayIconModule::new(
                    tray_item("org.old"),
                    "tray".into(),
                )),
            ),
            crate::config::ModuleActionsConfig::default(),
            ModuleInteractionProfile::PRIMARY_AND_SECONDARY,
        );

        let new_item = tray_item("org.new");
        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![new_item],
        ))));

        assert!(
            app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray:org.new")
        );
        assert!(
            !app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray:org.old")
        );
    }

    #[test]
    fn dynamic_child_removal_uses_structural_parent() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);
        let child = crate::modules::tray::TrayIconModule::new(tray_item("org.old"), "other".into());
        let child_id = child.id();

        app.modules.insert_with_actions(
            app.modules.len(),
            (Zone::End, Box::new(child)),
            crate::config::ModuleActionsConfig::default(),
            ModuleInteractionProfile::PRIMARY_AND_SECONDARY,
        );

        assert!(
            app.modules
                .take_dynamic_children_by_id("tray", ModuleKind::TrayIcon)
                .is_empty()
        );
        assert!(app.modules.get(&child_id).is_some());
        let removed = app
            .modules
            .take_dynamic_children_by_id("other", ModuleKind::TrayIcon);

        assert!(removed.contains_key(&child_id));
        assert!(app.modules.get(&child_id).is_none());
    }

    #[test]
    fn wrapped_tray_snapshot_updates_runtime_icons() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);

        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![tray_item("org.test.App")],
        ))));

        assert!(
            app.modules
                .iter()
                .any(|(_, m)| m.kind() == ModuleKind::TrayIcon
                    && m.id().display_name() == "tray:org.test.App")
        );
    }

    #[test]
    fn diagnostic_module_name_uses_runtime_origin_for_expanded_modules() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);

        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![tray_item("org.private.App")],
        ))));

        assert_eq!(
            app.modules
                .configured_module_name_for_instance(&ModuleId::tray("tray", "org.private.App")),
            "tray"
        );
    }

    #[test]
    fn tray_icon_inherits_actions_from_tray_placeholder() {
        let mut config = make_tray_config();
        config.modules[0]
            .actions
            .bindings
            .push(crate::config::ActionBinding {
                trigger: crate::config::ActionTrigger::RightClick,
                action: crate::config::PanelAction::Command(
                    crate::config::ConfiguredCommand::shell_for_test("notify-send tray"),
                ),
            });
        let (mut app, _) = App::boot(config, vec![]);

        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![tray_item("org.test.App")],
        ))));

        assert_eq!(
            app.modules.action_for(
                &ModuleId::tray("tray", "org.test.App"),
                &crate::config::ActionTrigger::RightClick,
            ),
            Some(&crate::config::PanelAction::Command(
                crate::config::ConfiguredCommand::shell_for_test("notify-send tray")
            ))
        );
    }

    #[test]
    fn workspace_item_inherits_actions_from_workspaces_placeholder() {
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "workspaces".into(),
                module_type: "workspaces".into(),
                params: ModuleParams::Workspaces(crate::config::WorkspacesConfig::default()),
                actions: crate::config::ModuleActionsConfig {
                    bindings: vec![crate::config::ActionBinding {
                        trigger: crate::config::ActionTrigger::Click,
                        action: crate::config::PanelAction::Command(
                            crate::config::ConfiguredCommand::shell_for_test(
                                "notify-send workspace",
                            ),
                        ),
                    }],
                },
            }],
            ..Config::default()
        };
        config.bars[0].modules.start = vec!["workspaces".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let snapshot =
            crate::wayland_windows::Snapshot::niri(vec![make_workspace(0, true)], vec![]);
        let _ = app.update(Message::Niri(NiriEvent::Snapshot(snapshot)));

        assert_eq!(
            app.modules.action_for(
                &ModuleId::workspace("workspaces", 1),
                &crate::config::ActionTrigger::Click,
            ),
            Some(&crate::config::PanelAction::Command(
                crate::config::ConfiguredCommand::shell_for_test("notify-send workspace")
            ))
        );
    }

    #[test]
    fn tray_snapshot_handles_multiple_placeholders_after_existing_icons() {
        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "tray-left".into(),
                    module_type: "tray".into(),
                    params: ModuleParams::Tray(crate::config::TrayConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "tray-right".into(),
                    module_type: "tray".into(),
                    params: ModuleParams::Tray(crate::config::TrayConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Config::default()
        };
        config.bars[0].modules.start = vec!["tray-left".into(), "tray-right".into()];
        let (mut app, _) = App::boot(config, vec![]);

        let item_a = tray_item("org.a");
        let item_b = tray_item("org.b");

        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![item_a.clone(), item_b.clone()],
        ))));
        let _ = app.update(Message::Tray(TrayRuntimeEvent::Host(TrayEvent::Snapshot(
            vec![item_a, item_b],
        ))));

        let layout: Vec<(ModuleKind, String, String)> = app
            .modules
            .iter()
            .map(|(_, m)| {
                let id = m.id();
                (
                    m.kind(),
                    app.modules
                        .configured_module_name_for_instance(&id)
                        .to_owned(),
                    id.display_name(),
                )
            })
            .collect();
        assert_eq!(
            layout,
            vec![
                (ModuleKind::Tray, "tray-left".into(), "tray-left".into()),
                (
                    ModuleKind::TrayIcon,
                    "tray-left".into(),
                    "tray:tray-left:org.a".into()
                ),
                (
                    ModuleKind::TrayIcon,
                    "tray-left".into(),
                    "tray:tray-left:org.b".into()
                ),
                (ModuleKind::Tray, "tray-right".into(), "tray-right".into()),
                (
                    ModuleKind::TrayIcon,
                    "tray-right".into(),
                    "tray:tray-right:org.a".into()
                ),
                (
                    ModuleKind::TrayIcon,
                    "tray-right".into(),
                    "tray:tray-right:org.b".into()
                ),
            ]
        );
    }

    #[test]
    fn tray_item_removed_event_removes_path_qualified_runtime_icon() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);
        let item = TrayItem {
            service: ":1.42".into(),
            object_path: OwnedObjectPath::try_from("/CustomStatusNotifierItem").unwrap(),
            icon: crate::dbus::sni::host::TrayIcon::Named("app".into()),
            status: ItemStatus::Active,
            item_is_menu: false,
            menu_path: None,
            tooltip: None,
        };

        let _ = app.handle_tray_event(TrayEvent::Snapshot(vec![item]));
        assert!(
            app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray::1.42/CustomStatusNotifierItem")
        );

        let _ = app.handle_tray_event(TrayEvent::ItemRemoved(
            ":1.42/CustomStatusNotifierItem".into(),
        ));

        assert!(
            !app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray::1.42/CustomStatusNotifierItem")
        );
    }

    #[test]
    fn tray_item_removed_event_removes_default_path_unique_name_icon() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);
        let item = TrayItem {
            service: ":1.77".into(),
            object_path: OwnedObjectPath::try_from("/StatusNotifierItem").unwrap(),
            icon: crate::dbus::sni::host::TrayIcon::Named("app".into()),
            status: ItemStatus::Active,
            item_is_menu: false,
            menu_path: None,
            tooltip: None,
        };

        let _ = app.handle_tray_event(TrayEvent::Snapshot(vec![item]));
        assert!(
            app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray::1.77/StatusNotifierItem")
        );

        let _ = app.handle_tray_event(TrayEvent::ItemRemoved(":1.77/StatusNotifierItem".into()));

        assert!(
            !app.modules
                .iter()
                .any(|(_, m)| m.id().display_name() == "tray::1.77/StatusNotifierItem")
        );
    }

    #[test]
    fn tray_item_added_replaces_existing_path_qualified_icon() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);
        let item = TrayItem {
            service: ":1.88".into(),
            object_path: OwnedObjectPath::try_from("/CustomStatusNotifierItem").unwrap(),
            icon: crate::dbus::sni::host::TrayIcon::Named("app-old".into()),
            status: ItemStatus::Active,
            item_is_menu: false,
            menu_path: None,
            tooltip: None,
        };
        let replacement = TrayItem {
            icon: crate::dbus::sni::host::TrayIcon::Named("app-new".into()),
            ..item.clone()
        };

        let _ = app.handle_tray_event(TrayEvent::ItemAdded(item));
        let _ = app.handle_tray_event(TrayEvent::ItemAdded(replacement));

        let matches: Vec<_> = app
            .modules
            .iter()
            .filter(|(_, module)| {
                module.id().display_name() == "tray::1.88/CustomStatusNotifierItem"
            })
            .collect();
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn removing_dynamic_tray_icon_prunes_cached_module_state() {
        let (mut app, _) = App::boot(make_tray_config(), vec![]);
        let runtime_id = ModuleId::tray("tray", ":1.42/CustomStatusNotifierItem");
        let item = TrayItem {
            service: ":1.42".into(),
            object_path: OwnedObjectPath::try_from("/CustomStatusNotifierItem").unwrap(),
            icon: crate::dbus::sni::host::TrayIcon::Named("app".into()),
            status: ItemStatus::Active,
            item_is_menu: false,
            menu_path: None,
            tooltip: None,
        };

        let _ = app.handle_tray_event(TrayEvent::Snapshot(vec![item]));
        app.modules
            .set_state(runtime_id.clone(), ModuleState::Empty);
        let _ = app.handle_tray_event(TrayEvent::ItemRemoved(
            ":1.42/CustomStatusNotifierItem".into(),
        ));

        assert!(app.modules.state(&runtime_id).is_none());
    }
}
