use crate::chrono_catalog::StoryletCatalog;
use crate::chrono_dispatch::UnifiedDispatcher;
use crate::chrono_participants::PartIx;
use crate::chrono_runtime::{
    FlowGraphAsset, FlowGraphInstance, NodeExecutionState, NodeKind, RuntimeContext,
};
use crate::chrono_state::{BijectiveDelta, GameplayTagRegistry, PassionRegistry, WorldStateTable};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_AUTO_ADVANCE_MS: i64 = 600_000;
pub const START_EVENT: u32 = 0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunContent {
    pub registry: GameplayTagRegistry,
    pub dispatcher: UnifiedDispatcher,
    pub passion_registry: PassionRegistry,
    pub storylet_titles: BTreeMap<u16, String>,
    #[serde(default)]
    pub storylet_location_tags: BTreeMap<u16, crate::chrono_state::TagBitset>,
    pub entity_names: BTreeMap<u16, String>,
    pub start_storylet: u16,
    pub initial_world: WorldStateTable,
    pub content_revision: u64,
    #[serde(default)]
    pub root_asset: FlowGraphAsset,
    #[serde(default)]
    pub mission_assets: BTreeMap<String, FlowGraphAsset>,
    #[serde(default)]
    pub catalog: StoryletCatalog,
    #[serde(skip)]
    pub passion_indices: BTreeMap<(String, String), u16>,
    #[serde(default)]
    pub entity_game_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub participant_indices: BTreeMap<String, u16>,
    #[serde(default)]
    pub implicit_participant: bool,
    #[serde(default)]
    pub chronicle: crate::chrono_chronicle::ChronicleTable,
    #[serde(default)]
    pub connections: Vec<crate::chrono_space::Connection>,
    #[serde(default)]
    pub clock: Option<crate::chrono_space::Clock>,
}
fn storylet_at_location(
    content: &RunContent,
    world: &WorldStateTable,
    participant: PartIx,
    storylet: u16,
) -> bool {
    match content.storylet_location_tags.get(&storylet) {
        None => true,
        Some(mask) if mask.is_empty() => true,
        Some(mask) => world
            .active_location(participant)
            .and_then(|location| world.entity_tags.get(location as usize))
            .is_some_and(|tags| tags.intersects(mask)),
    }
}
impl RunContent {
    pub fn storylet_index(&self, id: &str) -> Option<u16> {
        self.catalog.resolve(id)
    }
    pub fn storylet_key(&self, index: u16) -> Option<&str> {
        self.catalog.key(index)
    }
    pub fn storylet_catalog(&self) -> &StoryletCatalog {
        &self.catalog
    }
    pub fn storylet_count(&self) -> usize {
        self.catalog.len()
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RunStart {
    Beginning,
    Storylet { storylet: u16 },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RunAction {
    Choose {
        node_guid: u32,
        output_pin: u16,
    },
    PlayStorylet {
        node_guid: u32,
        storylet: u16,
    },
    Topic {
        node_guid: u32,
        edge_id: u32,
    },
    Move {
        to: u16,
    },
    Transfer {
        to: PartIx,
        resource: u16,
        amount: u16,
    },
    Tell {
        to: PartIx,
        fact: u16,
    },
    Wait,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStep {
    pub index: u32,
    pub branch: u32,
    pub participant: PartIx,
    pub action: RunAction,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_plays: Vec<RulePlay>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePlay {
    pub participant: PartIx,
    pub storylet: StoryletRef,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryletRef {
    pub id: u16,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantView {
    pub id: PartIx,
    pub name: String,
    #[serde(default = "default_true")]
    pub human: bool,
}
fn default_true() -> bool {
    true
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub id: u16,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions_left: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<crate::chrono_space::MoveOption>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineView {
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceView {
    pub action: RunAction,
    pub label: String,
    pub enabled: bool,
    pub requirement: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneView {
    pub storylet: StoryletRef,
    pub lines: Vec<LineView>,
    pub choices: Vec<ChoiceView>,
    pub node_guid: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchView {
    pub id: u32,
    pub steps: Vec<RunStep>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub participant: PartIx,
    pub participants: Vec<ParticipantView>,
    pub place: Option<PlaceView>,
    pub scene: Option<SceneView>,
    pub also_here: Vec<StoryletRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<u32>,
    pub nothing_here: bool,
    pub ending: Option<StoryletRef>,
    pub steps: Vec<RunStep>,
    pub current_step: u32,
    pub branches: Vec<BranchView>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NearMiss {
    pub storylet: StoryletRef,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RunError {
    InvalidAction(String),
    Stalled {
        storylet: Option<u16>,
        node_guid: u32,
    },
    Engine(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PendingSelection {
    hub: u32,
    storylet: u16,
    participant: PartIx,
    hub_instance_id: u64,

    invocation: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Snapshot {
    world: WorldStateTable,
    instance: FlowGraphInstance,
    storylet: u16,
    selections: Vec<PendingSelection>,
    stalled: Option<RunError>,
    rule_played: Vec<(PartIx, u16)>,
    proposals: usize,
    event_log: usize,
    pending_rule_events: Vec<RuleEventData>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RewindLogs {
    proposals: Vec<(crate::actions::ActionProposal, crate::actions::Authority)>,
    event_log: Vec<RunEvent>,
    idempotency: BTreeMap<String, (String, crate::actions::ActionReceipt)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RuleEventData {
    participant: PartIx,
    node_guid: u32,
    storylet: u16,
    knowledge: Vec<(PartIx, u16)>,
    tellings: Vec<(PartIx, u16)>,
    deltas: Vec<BijectiveDelta>,
}
struct Checkpoint {
    world: WorldStateTable,
    instance: FlowGraphInstance,
    storylet: u16,
    selections: Vec<PendingSelection>,
    next_invocation: u64,
    stalled: Option<RunError>,
    rule_played: Vec<(PartIx, u16)>,
    revision: u64,
    next_event_id: u32,
    pending_deltas: Vec<BijectiveDelta>,
    pending_rule_events: Vec<RuleEventData>,
    branch: usize,
    current_step: u32,
    rewound: bool,
    branches_len: usize,
    steps_len: usize,
    snapshots_len: usize,
    branch_snapshots_len: usize,
    proposals_len: usize,
    event_log_len: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunKernel {
    world: WorldStateTable,
    instance: FlowGraphInstance,
    registry: GameplayTagRegistry,
    passion_registry: PassionRegistry,
    dispatcher: UnifiedDispatcher,
    branches: Vec<BranchView>,
    snapshots: Vec<Vec<Snapshot>>,
    branch: usize,
    current_step: u32,
    rewound: bool,
    storylet: u16,
    selections: Vec<PendingSelection>,
    next_invocation: u64,
    run_seed: u64,
    stalled: Option<RunError>,
    rule_played: Vec<(PartIx, u16)>,
    revision: u64,
    next_event_id: u32,
    proposals: Vec<(crate::actions::ActionProposal, crate::actions::Authority)>,
    idempotency: BTreeMap<String, (String, crate::actions::ActionReceipt)>,
    operations: Vec<crate::actions::RunOperation>,
    rewind_logs: Option<RewindLogs>,
    event_log: Vec<RunEvent>,
    pending_deltas: Vec<BijectiveDelta>,
    pending_rule_events: Vec<RuleEventData>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEvent {
    pub id: u32,
    pub step: u32,
    pub revision: u64,
    pub actor: PartIx,
    pub action: RunAction,
    pub parents: Vec<u32>,
    pub witnesses: Vec<PartIx>,
    pub deltas: Vec<BijectiveDelta>,
}

fn participant_vertex(world: &WorldStateTable, participant: PartIx) -> Option<String> {
    let entity = *world.participants.entity.get(participant as usize)?;
    world
        .vertices
        .iter()
        .find(|v| v.entity_index == Some(entity))
        .map(|v| v.vertex_id.clone())
}

fn inventory(
    world: &WorldStateTable,
    participant: PartIx,
) -> Option<(String, Vec<crate::chrono_state::AttributeValue>, usize)> {
    use crate::chrono_state::AttributeValue as A;
    let owner = participant_vertex(world, participant)?;
    let vertex = world.vertex(&owner)?;
    let A::Array(items) = vertex.attributes.get("prop.__inventory_items")? else {
        return None;
    };
    let (A::Int(columns), A::Int(rows)) = (
        vertex.attributes.get("prop.__inventory_columns")?,
        vertex.attributes.get("prop.__inventory_rows")?,
    ) else {
        return None;
    };
    if *columns < 1 || *rows < 1 {
        return None;
    }
    Some((
        owner,
        items.clone(),
        (*columns as usize).saturating_mul(*rows as usize),
    ))
}

fn transfer_resource(
    world: &mut WorldStateTable,
    from: PartIx,
    to: PartIx,
    resource: u16,
    amount: u16,
) -> Result<BijectiveDelta, RunError> {
    use crate::chrono_state::{AttributeValue as A, BijectiveDelta};
    let here = world.active_location(from);
    if here.is_none() || here != world.active_location(to) {
        return Err(RunError::InvalidAction(
            "transfer requires co-location".into(),
        ));
    }
    if amount == 0 {
        return Err(RunError::InvalidAction(
            "transfer amount must be positive".into(),
        ));
    }
    let item = world
        .vertices
        .iter()
        .find(|v| v.entity_index == Some(resource))
        .ok_or_else(|| RunError::InvalidAction("unknown resource".into()))?;
    if item.attributes.get("prop.__inventory_item") != Some(&A::Bool(true)) {
        return Err(RunError::InvalidAction(
            "resource is not an inventory item".into(),
        ));
    }
    let item_ref = A::EntityRef(item.vertex_id.clone());
    let (from_owner, mut from_items, _) = inventory(world, from)
        .ok_or_else(|| RunError::InvalidAction("actor has no inventory".into()))?;
    let (to_owner, mut to_items, capacity) = inventory(world, to)
        .ok_or_else(|| RunError::InvalidAction("recipient has no inventory".into()))?;
    let available = from_items
        .iter()
        .filter(|value| **value == item_ref)
        .count();
    if available < amount as usize {
        return Err(RunError::InvalidAction(
            "insufficient resource holdings".into(),
        ));
    }
    if to_items.len().saturating_add(amount as usize) > capacity {
        return Err(RunError::InvalidAction(
            "recipient inventory is full".into(),
        ));
    }
    for _ in 0..amount {
        let index = from_items
            .iter()
            .position(|value| *value == item_ref)
            .unwrap();
        from_items.remove(index);
        to_items.push(item_ref.clone());
    }
    let before_from = world
        .apply_property_command(
            &from_owner,
            "prop.__inventory_items",
            "set",
            A::Array(from_items),
        )
        .map_err(|e| RunError::InvalidAction(e.to_string()))?;
    let before_to = world
        .apply_property_command(
            &to_owner,
            "prop.__inventory_items",
            "set",
            A::Array(to_items),
        )
        .map_err(|e| RunError::InvalidAction(e.to_string()))?;
    Ok(BijectiveDelta {
        graph_diffs: vec![before_from, before_to],
        ..Default::default()
    })
}
impl RunKernel {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn current_step(&self) -> u32 {
        self.current_step
    }
    pub fn recorded_receipt(
        &self,
        operation: &crate::actions::RunOperation,
    ) -> Option<Result<crate::actions::ActionReceipt, crate::actions::ActionRejection>> {
        let key = match operation {
            crate::actions::RunOperation::Action { proposal, .. } => &proposal.idempotency_key,
            crate::actions::RunOperation::Rewind { request, .. } => &request.idempotency_key,
        };
        let (body, receipt) = self.idempotency.get(key)?;
        Some(
            if *body == serde_json::to_string(operation).unwrap_or_default() {
                let mut receipt = receipt.clone();
                receipt.duplicate = true;
                Ok(receipt)
            } else {
                Err(crate::actions::ActionRejection {
                    reason: "idempotency key reused with different body".into(),
                })
            },
        )
    }
    pub fn world(&self) -> &WorldStateTable {
        &self.world
    }
    pub fn instance(&self) -> &FlowGraphInstance {
        &self.instance
    }
    fn history_lengths(instance: &FlowGraphInstance, lengths: &mut BTreeMap<u64, usize>) {
        lengths.insert(instance.instance_id, instance.history.commits.len());
        for node in &instance.nodes {
            if let Some(child) = node.sub_graph.as_deref() {
                Self::history_lengths(child, lengths);
            }
        }
    }
    fn collect_new_deltas(
        instance: &FlowGraphInstance,
        old: &BTreeMap<u64, usize>,
        deltas: &mut Vec<BijectiveDelta>,
    ) {
        let start = old.get(&instance.instance_id).copied().unwrap_or(1);
        deltas.extend(
            instance
                .history
                .commits
                .iter()
                .skip(start)
                .map(|commit| commit.delta.clone()),
        );
        for node in &instance.nodes {
            if let Some(child) = node.sub_graph.as_deref() {
                Self::collect_new_deltas(child, old, deltas);
            }
        }
    }
    fn reference(content: &RunContent, id: u16) -> StoryletRef {
        StoryletRef {
            id,
            title: content
                .storylet_titles
                .get(&id)
                .cloned()
                .unwrap_or_else(|| id.to_string()),
            key: content.storylet_key(id).map(str::to_string),
        }
    }
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            world: self.world.clone(),
            instance: self.instance.clone(),
            storylet: self.storylet,
            selections: self.selections.clone(),
            next_invocation: self.next_invocation,
            stalled: self.stalled.clone(),
            rule_played: self.rule_played.clone(),
            revision: self.revision,
            next_event_id: self.next_event_id,
            pending_deltas: self.pending_deltas.clone(),
            pending_rule_events: self.pending_rule_events.clone(),
            branch: self.branch,
            current_step: self.current_step,
            rewound: self.rewound,
            branches_len: self.branches.len(),
            steps_len: self.branches[self.branch].steps.len(),
            snapshots_len: self.snapshots.len(),
            branch_snapshots_len: self.snapshots[self.branch].len(),
            proposals_len: self.proposals.len(),
            event_log_len: self.event_log.len(),
        }
    }
    fn rollback(&mut self, c: Checkpoint) {
        self.world = c.world;
        self.instance = c.instance;
        self.storylet = c.storylet;
        self.selections = c.selections;
        self.next_invocation = c.next_invocation;
        self.stalled = c.stalled;
        self.rule_played = c.rule_played;
        self.revision = c.revision;
        self.next_event_id = c.next_event_id;
        self.pending_deltas = c.pending_deltas;
        self.pending_rule_events = c.pending_rule_events;
        self.branch = c.branch;
        self.current_step = c.current_step;
        self.rewound = c.rewound;
        self.branches.truncate(c.branches_len);
        self.branches[c.branch].steps.truncate(c.steps_len);
        self.snapshots.truncate(c.snapshots_len);
        self.snapshots[c.branch].truncate(c.branch_snapshots_len);
        self.proposals.truncate(c.proposals_len);
        self.event_log.truncate(c.event_log_len);
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            world: self.world.clone(),
            instance: self.instance.clone(),
            storylet: self.storylet,
            selections: self.selections.clone(),
            stalled: self.stalled.clone(),
            rule_played: self.rule_played.clone(),
            proposals: self.proposals.len(),
            event_log: self.event_log.len(),
            pending_rule_events: self.pending_rule_events.clone(),
        }
    }
    fn pending_priority(instance: &FlowGraphInstance, hub: bool) -> Option<u32> {
        for node in &instance.nodes {
            if let Some(child) = node.sub_graph.as_deref()
                && let Some(guid) = Self::pending_priority(child, hub)
            {
                return Some(guid);
            }
        }
        instance.nodes.iter().find_map(|node| {
            if node.state != NodeExecutionState::ActiveLatent {
                return None;
            }
            let def = instance.asset.node(node.node_guid)?;
            let matches = if hub {
                matches!(def.kind, NodeKind::QbnHub { .. })
            } else {
                matches!(
                    def.kind,
                    NodeKind::Choice { .. } | NodeKind::WaypointConversation { .. }
                )
            };
            matches.then_some(node.node_guid)
        })
    }
    fn pending_in(instance: &FlowGraphInstance) -> Option<u32> {
        Self::pending_priority(instance, false).or_else(|| Self::pending_priority(instance, true))
    }
    fn instance_by_id_mut(
        instance: &mut FlowGraphInstance,
        id: u64,
    ) -> Option<&mut FlowGraphInstance> {
        if instance.instance_id == id {
            return Some(instance);
        }
        instance
            .nodes
            .iter_mut()
            .filter_map(|n| n.sub_graph.as_deref_mut())
            .find_map(|child| Self::instance_by_id_mut(child, id))
    }
    fn scene_busy(&self, selection: &PendingSelection) -> bool {
        fn owns_work(instance: &FlowGraphInstance, invocation: u64) -> bool {
            instance
                .tokens
                .iter()
                .any(|token| instance.token_invocations.get(&token.token_id) == Some(&invocation))
                || instance.nodes.iter().any(|node| {
                    (node.state == NodeExecutionState::ActiveLatent
                        && instance.node_invocations.get(&node.node_guid) == Some(&invocation))
                        || node
                            .sub_graph
                            .as_deref()
                            .is_some_and(|child| owns_work(child, invocation))
                })
        }
        owns_work(&self.instance, selection.invocation)
    }
    fn pending(&self) -> Option<u32> {
        Self::pending_in(&self.instance)
    }
    fn owner(instance: &FlowGraphInstance, guid: u32) -> Option<&FlowGraphInstance> {
        for child in instance.nodes.iter().filter_map(|n| n.sub_graph.as_deref()) {
            if let Some(owner) = Self::owner(child, guid) {
                return Some(owner);
            }
        }
        if instance
            .node(guid)
            .is_some_and(|node| node.state == NodeExecutionState::ActiveLatent)
        {
            Some(instance)
        } else {
            None
        }
    }
    fn owner_mut(instance: &mut FlowGraphInstance, guid: u32) -> Option<&mut FlowGraphInstance> {
        let child_index = instance.nodes.iter().position(|n| {
            n.sub_graph
                .as_deref()
                .is_some_and(|child| Self::owner(child, guid).is_some())
        });
        if let Some(i) = child_index {
            return Self::owner_mut(instance.nodes[i].sub_graph.as_deref_mut().unwrap(), guid);
        }
        if instance
            .node(guid)
            .is_some_and(|node| node.state == NodeExecutionState::ActiveLatent)
        {
            Some(instance)
        } else {
            None
        }
    }
    fn has_queued_tokens(instance: &FlowGraphInstance) -> bool {
        !instance.tokens.is_empty()
            || instance
                .nodes
                .iter()
                .filter_map(|node| node.sub_graph.as_deref())
                .any(Self::has_queued_tokens)
    }
    fn auto_advance(&mut self) -> Result<(), RunError> {
        let start = self.instance.clock_ms;
        loop {
            if !Self::has_queued_tokens(&self.instance)
                && let Some(selection) = self.selections.last().cloned()
                && self.pending() == Some(selection.hub)
                && !self.scene_busy(&selection)
            {
                let mut ctx = RuntimeContext::with_registries(
                    &mut self.world,
                    &self.dispatcher,
                    &self.registry,
                    &self.passion_registry,
                );
                let owner = Self::instance_by_id_mut(&mut self.instance, selection.hub_instance_id)
                    .ok_or_else(|| RunError::Engine("selection hub disappeared".into()))?;
                owner.acting_participant = selection.participant;
                owner
                    .complete_reserved_storylet(&mut ctx, selection.hub, selection.storylet)
                    .map_err(|e| RunError::Engine(e.to_string()))?;
                self.selections.pop();
                continue;
            }
            let waiting_on_scene = self.selections.last().is_some_and(|selection| {
                self.scene_busy(selection) && self.pending() == Some(selection.hub)
            });
            if self.pending().is_some()
                && !waiting_on_scene
                && !Self::has_queued_tokens(&self.instance)
            {
                return Ok(());
            }
            let active = self
                .instance
                .nodes
                .iter()
                .any(|n| n.state == NodeExecutionState::ActiveLatent);
            if self.instance.tokens.is_empty() && !active {
                return Ok(());
            }
            if self.instance.clock_ms.saturating_sub(start) >= MAX_AUTO_ADVANCE_MS {
                return Err(RunError::Stalled {
                    storylet: Some(self.storylet),
                    node_guid: self
                        .instance
                        .nodes
                        .iter()
                        .find(|n| n.state == NodeExecutionState::ActiveLatent)
                        .map_or(0, |n| n.node_guid),
                });
            }
            let mut ctx = RuntimeContext::with_registries(
                &mut self.world,
                &self.dispatcher,
                &self.registry,
                &self.passion_registry,
            );
            self.instance
                .tick(&mut ctx, 1000)
                .map_err(|e| RunError::Engine(e.to_string()))?;
        }
    }
    pub fn start(content: &RunContent, start: RunStart, seed: u64) -> Result<Self, RunError> {
        let (run, stalled) = Self::start_preserving_stall(content, start, seed)?;
        if let Some(error) = stalled {
            Err(error)
        } else {
            Ok(run)
        }
    }
    pub fn start_preserving_stall(
        content: &RunContent,
        start: RunStart,
        seed: u64,
    ) -> Result<(Self, Option<RunError>), RunError> {
        let mut instance = FlowGraphInstance::new(1, content.root_asset.clone(), seed)
            .map_err(|e| RunError::Engine(e.to_string()))?;
        instance
            .attach_mission_assets(&content.mission_assets, seed)
            .map_err(|e| RunError::Engine(e.to_string()))?;
        let mut world = content.initial_world.clone();
        world.ensure_participants();
        if let (Some(clock), None) = (&content.clock, &world.clock) {
            world.clock = Some(crate::chrono_space::ClockState::new(
                clock,
                world.participants.len(),
            ));
        }
        let storylet = match start {
            RunStart::Beginning => content.start_storylet,
            RunStart::Storylet { storylet } => storylet,
        };
        if matches!(start, RunStart::Beginning) {
            instance
                .start()
                .map_err(|e| RunError::Engine(e.to_string()))?;
        } else {
            let start_guid = content
                .dispatcher
                .storylet(storylet)
                .ok_or_else(|| RunError::InvalidAction("unknown storylet".into()))?
                .payload_node_guid;
            let key = content.storylet_key(storylet);
            let guid = instance
                .asset
                .nodes
                .iter()
                .find(|node| {
                    matches!(node.kind, NodeKind::Poi { .. })
                        && (node.node_guid == start_guid
                            || key.is_some_and(|key| {
                                node.payload.get("storyletId").and_then(|v| v.as_str()) == Some(key)
                            }))
                })
                .map(|node| node.node_guid)
                .ok_or_else(|| {
                    RunError::InvalidAction("storylet has no point of interest".into())
                })?;
            let mut ctx = RuntimeContext::with_registries(
                &mut world,
                &content.dispatcher,
                &content.registry,
                &content.passion_registry,
            );
            instance
                .invoke_story_to_poi(&mut ctx, guid, &BTreeMap::new())
                .map_err(|e| RunError::Engine(e.to_string()))?;
            instance
                .resume_from_poi(guid)
                .map_err(|e| RunError::Engine(e.to_string()))?;
        }
        let initial_witnesses = (0..world.participants.len() as PartIx).collect();
        let mut run = Self {
            world,
            instance,
            registry: content.registry.clone(),
            passion_registry: content.passion_registry.clone(),
            dispatcher: content.dispatcher.clone(),
            branches: vec![BranchView {
                id: 0,
                steps: vec![],
            }],
            snapshots: vec![vec![]],
            branch: 0,
            current_step: 0,
            rewound: false,
            storylet,
            selections: Vec::new(),
            next_invocation: 1,
            run_seed: seed,
            stalled: None,
            rule_played: Vec::new(),
            revision: 0,
            next_event_id: 1,
            proposals: Vec::new(),
            idempotency: BTreeMap::new(),
            operations: Vec::new(),
            rewind_logs: None,
            event_log: vec![RunEvent {
                id: 0,
                step: 0,
                revision: 0,
                actor: 0,
                action: RunAction::Wait,
                parents: Vec::new(),
                witnesses: initial_witnesses,
                deltas: Vec::new(),
            }],
            pending_deltas: Vec::new(),
            pending_rule_events: Vec::new(),
        };
        let stalled = match run.auto_advance() {
            Ok(()) => None,
            Err(e @ RunError::Stalled { .. }) => Some(e),
            Err(e) => return Err(e),
        };
        run.stalled = stalled.clone();
        for row in &mut run.world.knowledge.rows {
            row.source_event = START_EVENT;
        }
        for row in &mut run.world.telling.rows {
            row.source_event = START_EVENT;
        }
        let initial = run.snapshot();
        run.snapshots[0].push(initial);
        Ok((run, stalled))
    }
    pub fn storylets_at(
        &self,
        content: &RunContent,
        participant: PartIx,
        location: u16,
    ) -> Vec<StoryletRef> {
        if participant as usize >= self.world.participants.len()
            || location as usize >= self.world.entity_tags.len()
        {
            return Vec::new();
        }
        let Some(guid) = self.pending() else {
            return Vec::new();
        };
        let Some(owner) = Self::owner(&self.instance, guid) else {
            return Vec::new();
        };
        if !owner
            .asset
            .node(guid)
            .is_some_and(|def| matches!(def.kind, NodeKind::QbnHub { .. }))
        {
            return Vec::new();
        }
        let mut world = self.world.clone();
        world.apply_move(participant, Some(location), &mut BijectiveDelta::default());
        let ctx = RuntimeContext::with_registries(
            &mut world,
            &self.dispatcher,
            &self.registry,
            &self.passion_registry,
        );
        owner
            .present_deck_for(&ctx, guid, participant)
            .unwrap_or_default()
            .into_iter()
            .filter(|id| storylet_at_location(content, ctx.state, participant, *id))
            .map(|id| Self::reference(content, id))
            .collect()
    }
    pub fn architect_view(&self, content: &RunContent, participant: PartIx) -> RunView {
        self.view_internal(content, participant, true)
    }
    pub fn observe(&self, content: &RunContent, actor: PartIx) -> crate::observation::Observation {
        let view = self.view_internal(content, actor, false);
        let available_actions = self.available_actions(content, actor);
        let scene = self
            .pending()
            .and_then(|guid| {
                let owner = Self::owner(&self.instance, guid)?;
                (owner.acting_participant == actor)
                    .then(|| view.scene.clone())
                    .flatten()
            })
            .map(|mut scene| {
                scene.lines.clear();
                scene
            });
        crate::observation::Observation {
            actor,
            place: view.place,
            co_present: self.world.participants.colocated(actor).collect(),
            scene,
            available_actions,
            knowledge: self.world.knowledge.rows_for(actor).to_vec(),
            witnessed_events: self
                .event_log
                .iter()
                .filter(|e| e.actor == actor || e.witnesses.contains(&actor))
                .map(|e| e.id)
                .collect(),
        }
    }
    fn available_actions(&self, content: &RunContent, actor: PartIx) -> Vec<RunAction> {
        let mut out = vec![RunAction::Wait];
        let view = self.view_internal(content, actor, false);
        if self
            .pending()
            .and_then(|guid| Self::owner(&self.instance, guid))
            .is_some_and(|owner| owner.acting_participant == actor)
            && let Some(scene) = view.scene
        {
            out.extend(
                scene
                    .choices
                    .into_iter()
                    .filter(|c| c.enabled)
                    .map(|c| c.action),
            );
        }
        if let Some(hub) = view.hub {
            out.extend(view.also_here.iter().map(|s| RunAction::PlayStorylet {
                node_guid: hub,
                storylet: s.id,
            }));
        }
        if let Some(place) = view.place {
            out.extend(
                place
                    .moves
                    .into_iter()
                    .filter(|m| m.enabled)
                    .map(|m| RunAction::Move { to: m.to }),
            );
        }
        if content.connections.is_empty()
            && let Some(location) = self.world.active_location(actor)
        {
            let source = self.world.vertices.iter().find(|v| {
                v.layers
                    .contains(&crate::chrono_state::GraphLayer::Location)
                    && v.entity_index == Some(location)
            });
            if let Some(source) = source {
                for edge in
                    self.world.edges.iter().filter(|e| {
                        e.relation_type == "connected" && e.source_id == source.vertex_id
                    })
                {
                    if let Some(to) = self
                        .world
                        .vertices
                        .iter()
                        .find(|v| {
                            v.vertex_id == edge.target_id
                                && v.layers
                                    .contains(&crate::chrono_state::GraphLayer::Location)
                        })
                        .and_then(|v| v.entity_index)
                    {
                        out.push(RunAction::Move { to });
                    }
                }
            }
        }
        for other in self.world.participants.colocated(actor) {
            for row in self.world.knowledge.rows_for(actor) {
                if self.world.knowledge.knows(other, row.fact).is_none() {
                    out.push(RunAction::Tell {
                        to: other,
                        fact: row.fact,
                    });
                }
            }
            if let Some((_, items, _)) = inventory(&self.world, actor) {
                let mut counts = BTreeMap::<u16, u16>::new();
                for item in items {
                    if let crate::chrono_state::AttributeValue::EntityRef(id) = item
                        && let Some(entity) = self
                            .world
                            .vertex(&id)
                            .and_then(|vertex| vertex.entity_index)
                    {
                        let count = counts.entry(entity).or_default();
                        *count = count.saturating_add(1);
                    }
                }
                for (resource, count) in counts {
                    for amount in 1..=count {
                        out.push(RunAction::Transfer {
                            to: other,
                            resource,
                            amount,
                        });
                    }
                }
            }
        }
        out
    }
    pub fn propose(
        &mut self,
        content: &RunContent,
        authority: crate::actions::Authority,
        proposal: crate::actions::ActionProposal,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        self.propose_checked(content, authority, proposal, true)
    }
    fn propose_checked(
        &mut self,
        content: &RunContent,
        authority: crate::actions::Authority,
        proposal: crate::actions::ActionProposal,
        enforce_revision: bool,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        use crate::chrono_participants::Controller;
        let reject = |reason: &str| crate::actions::ActionRejection {
            reason: reason.into(),
        };
        let actor = proposal.actor as usize;
        if actor >= self.world.participants.len() {
            return Err(reject("unknown actor"));
        }
        let controlled = match authority {
            crate::actions::Authority::Architect => true,
            crate::actions::Authority::Policy => {
                self.world.participants.controller[actor] == Controller::Rule
            }
            crate::actions::Authority::Human { seat } => {
                self.world.participants.controller[actor] == Controller::Human { seat }
            }
        };
        if !controlled {
            return Err(reject("authority does not control actor"));
        }
        let operation = crate::actions::RunOperation::Action {
            authority,
            proposal: proposal.clone(),
        };
        if let Some(recorded) = self.recorded_receipt(&operation) {
            return recorded;
        }
        let body = serde_json::to_string(&operation).unwrap_or_default();
        if enforce_revision && proposal.expected_revision != self.revision {
            return Err(reject("stale revision"));
        }
        if !self
            .available_actions(content, proposal.actor)
            .contains(&proposal.action)
        {
            return Err(reject("action is not currently available"));
        }
        if proposal.idempotency_key.trim().is_empty() {
            return Err(reject("idempotency key is empty"));
        }
        let backup = self.checkpoint();
        let mut old_history_lengths = BTreeMap::new();
        Self::history_lengths(&self.instance, &mut old_history_lengths);
        let step = match self.act_internal(content, proposal.actor, proposal.action.clone()) {
            Ok((step, _)) => step,
            Err(error) => {
                self.rollback(backup);
                return Err(reject(&format!("{error:?}")));
            }
        };
        self.revision = match self.revision.checked_add(1) {
            Some(revision) => revision,
            None => {
                self.rollback(backup);
                return Err(reject("revision overflow"));
            }
        };
        let id = self.next_event_id;
        let Some(next_event_id) = self.next_event_id.checked_add(1) else {
            self.rollback(backup);
            return Err(reject("event id overflow"));
        };
        self.next_event_id = next_event_id;
        let mut deltas = Vec::new();
        Self::collect_new_deltas(&self.instance, &old_history_lengths, &mut deltas);
        deltas.append(&mut self.pending_deltas);
        let witnesses = self.world.participants.colocated(proposal.actor).collect();
        for row in &mut self.world.knowledge.rows {
            if !backup
                .world
                .knowledge
                .rows
                .iter()
                .any(|old| old.holder == row.holder && old.fact == row.fact)
            {
                row.source_event = id;
            }
        }
        for row in &mut self.world.telling.rows {
            if !backup
                .world
                .telling
                .rows
                .iter()
                .any(|old| old.holder == row.holder && old.entry == row.entry)
            {
                row.source_event = id;
            }
        }
        self.event_log.push(RunEvent {
            id,
            step,
            revision: self.revision,
            actor: proposal.actor,
            action: proposal.action.clone(),
            parents: Vec::new(),
            witnesses,
            deltas,
        });
        let rule_events = std::mem::take(&mut self.pending_rule_events);
        for rule in rule_events {
            let rule_id = self.next_event_id;
            self.next_event_id = match self.next_event_id.checked_add(1) {
                Some(next) => next,
                None => {
                    self.rollback(backup);
                    return Err(reject("event id overflow"));
                }
            };
            self.revision = match self.revision.checked_add(1) {
                Some(next) => next,
                None => {
                    self.rollback(backup);
                    return Err(reject("revision overflow"));
                }
            };
            for row in &mut self.world.knowledge.rows {
                if rule.knowledge.contains(&(row.holder, row.fact)) {
                    row.source_event = rule_id;
                }
            }
            for row in &mut self.world.telling.rows {
                if rule.tellings.contains(&(row.holder, row.entry)) {
                    row.source_event = rule_id;
                }
            }
            self.event_log.push(RunEvent {
                id: rule_id,
                step,
                revision: self.revision,
                actor: rule.participant,
                action: RunAction::PlayStorylet {
                    node_guid: rule.node_guid,
                    storylet: rule.storylet,
                },
                parents: vec![id],
                witnesses: self
                    .world
                    .participants
                    .colocated(rule.participant)
                    .collect(),
                deltas: rule.deltas,
            });
        }
        let receipt = crate::actions::ActionReceipt {
            event_id: id,
            revision: self.revision,
            step,
            duplicate: false,
        };
        self.idempotency
            .insert(proposal.idempotency_key.clone(), (body, receipt.clone()));
        self.proposals.push((proposal, authority));
        self.operations.push(operation);
        self.rewind_logs = None;
        let snapshot = self.snapshot();
        self.snapshots[self.branch].push(snapshot);
        Ok(receipt)
    }
    pub fn explain(&self, event_id: u32) -> Option<Vec<RunEvent>> {
        if event_id == START_EVENT {
            return Some(Vec::new());
        }
        let mut pending = vec![event_id];
        let mut ids = Vec::new();
        while let Some(id) = pending.pop() {
            if ids.contains(&id) {
                continue;
            }
            let event = self.event_log.iter().find(|event| event.id == id)?;
            ids.push(id);
            pending.extend(event.parents.iter().copied());
        }
        Some(
            self.event_log
                .iter()
                .filter(|event| ids.contains(&event.id))
                .cloned()
                .collect(),
        )
    }
    pub fn replay(
        content: &RunContent,
        start: RunStart,
        seed: u64,
        proposals: &[(crate::actions::Authority, crate::actions::ActionProposal)],
    ) -> Result<Self, crate::actions::ActionRejection> {
        let mut run =
            Self::start(content, start, seed).map_err(|e| crate::actions::ActionRejection {
                reason: format!("{e:?}"),
            })?;
        for (authority, p) in proposals {
            run.propose(content, *authority, p.clone())?;
        }
        Ok(run)
    }
    pub(crate) fn exploration_view(&self, content: &RunContent, participant: PartIx) -> RunView {
        self.view_internal(content, participant, false)
    }
    fn view_internal(
        &self,
        content: &RunContent,
        participant: PartIx,
        include_timeline: bool,
    ) -> RunView {
        let participants = self
            .world
            .participants
            .keys
            .iter()
            .enumerate()
            .map(|(i, n)| ParticipantView {
                id: i as u16,
                name: n.clone(),
                human: matches!(
                    self.world.participants.controller.get(i),
                    Some(crate::chrono_participants::Controller::Human { .. })
                ),
            })
            .collect();
        let place = self.world.active_location(participant).map(|id| PlaceView {
            id,
            name: content
                .entity_names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| id.to_string()),
            clock_label: content
                .clock
                .as_ref()
                .zip(self.world.clock.as_ref())
                .and_then(|(clock, state)| clock.slot_labels.get(state.slot as usize).cloned()),
            actions_left: self
                .world
                .clock
                .as_ref()
                .and_then(|state| state.actions_left.get(participant as usize).copied()),
            moves: crate::chrono_space::moves_for(&self.world, content, participant),
        });
        let lines: Vec<LineView> = self
            .instance
            .call_history()
            .iter()
            .filter_map(|entry| self.instance.asset.node(entry.node_guid))
            .filter_map(|node| {
                let data = node.payload.get("nodeData")?;
                if data.get("type").and_then(|v| v.as_str()) != Some("dialog") {
                    return None;
                }
                data.get("text")
                    .and_then(|v| v.as_str())
                    .filter(|text| !text.is_empty())
                    .map(|text| LineView {
                        text: text.to_string(),
                    })
            })
            .collect();
        let mut also_here = vec![];
        let mut hub = None;
        let mut scene = None;
        if let Some(guid) = self.pending()
            && let Some(owner) = Self::owner(&self.instance, guid)
            && let Some(def) = owner.asset.node(guid)
        {
            match &def.kind {
                NodeKind::Choice { .. } => {
                    let choices = def
                        .output_pins
                        .iter()
                        .enumerate()
                        .map(|(i, p)| ChoiceView {
                            action: RunAction::Choose {
                                node_guid: guid,
                                output_pin: i as u16,
                            },
                            label: def
                                .payload
                                .get("nodeData")
                                .and_then(|x| x.get("choices"))
                                .and_then(|x| x.get(i))
                                .and_then(|x| x.get("text"))
                                .and_then(|x| x.as_str())
                                .unwrap_or(&p.pin_name)
                                .to_string(),
                            enabled: true,
                            requirement: None,
                        })
                        .collect();
                    scene = Some(SceneView {
                        storylet: Self::reference(content, self.storylet),
                        lines: lines.clone(),
                        choices,
                        node_guid: guid,
                    });
                }
                NodeKind::WaypointConversation { graph, .. } => {
                    let current = owner
                        .node(guid)
                        .map(|n| n.current_topic_id.as_str())
                        .unwrap_or("");
                    let choices = graph
                        .edges
                        .iter()
                        .enumerate()
                        .filter(|(_, edge)| edge.from_topic_id == current)
                        .map(|(i, edge)| ChoiceView {
                            action: RunAction::Topic {
                                node_guid: guid,
                                edge_id: i as u32,
                            },
                            label: if edge.to_topic_id.is_empty() {
                                edge.edge_id.clone()
                            } else {
                                edge.to_topic_id.clone()
                            },
                            enabled: true,
                            requirement: None,
                        })
                        .collect();
                    scene = Some(SceneView {
                        storylet: Self::reference(content, self.storylet),
                        lines: lines.clone(),
                        choices,
                        node_guid: guid,
                    });
                }
                NodeKind::QbnHub { .. } => {
                    hub = Some(guid);
                    let mut copy = self.world.clone();
                    let ctx = RuntimeContext::with_registries(
                        &mut copy,
                        &self.dispatcher,
                        &self.registry,
                        &self.passion_registry,
                    );
                    also_here = owner
                        .present_deck_for(&ctx, guid, participant)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|id| storylet_at_location(content, &self.world, participant, *id))
                        .map(|id| Self::reference(content, id))
                        .collect();
                }
                _ => {}
            }
        }
        let ending = if self.pending().is_none()
            && self.instance.tokens.is_empty()
            && self
                .dispatcher
                .storylet(self.storylet)
                .is_some_and(|d| d.is_ending)
        {
            Some(Self::reference(content, self.storylet))
        } else {
            None
        };
        let nothing_here = scene.is_none() && also_here.is_empty() && ending.is_none();
        RunView {
            participant,
            participants,
            place,
            scene,
            also_here,
            hub,
            nothing_here,
            ending,
            steps: if include_timeline {
                self.branches[self.branch].steps[..self.current_step as usize].to_vec()
            } else {
                Vec::new()
            },
            current_step: self.current_step,
            branches: if include_timeline {
                self.branches.clone()
            } else {
                Vec::new()
            },
        }
    }
    fn act_internal(
        &mut self,
        content: &RunContent,
        participant: PartIx,
        action: RunAction,
    ) -> Result<(u32, Option<RunError>), RunError> {
        self.pending_deltas.clear();
        if participant as usize >= self.world.participants.len() {
            return Err(RunError::InvalidAction("unknown participant".into()));
        }
        if content.clock.is_some()
            && self
                .world
                .clock
                .as_ref()
                .and_then(|state| state.actions_left.get(participant as usize))
                .is_some_and(|left| *left == 0)
        {
            return Err(RunError::InvalidAction(
                "no actions left in this slot".into(),
            ));
        }
        self.instance.acting_participant = participant;
        let pending = self.pending();
        let result = (|| {
            let mut ctx = RuntimeContext::with_registries(
                &mut self.world,
                &self.dispatcher,
                &self.registry,
                &self.passion_registry,
            );
            match action {
                RunAction::Choose {
                    node_guid,
                    output_pin,
                } => {
                    if pending != Some(node_guid) {
                        return Err(RunError::InvalidAction("choice is not pending".into()));
                    }
                    let owner = Self::owner_mut(&mut self.instance, node_guid)
                        .ok_or_else(|| RunError::InvalidAction("unknown node".into()))?;
                    owner.acting_participant = participant;
                    let pin = owner
                        .asset
                        .node(node_guid)
                        .and_then(|d| d.output_pins.get(output_pin as usize))
                        .map(|p| p.pin_name.clone())
                        .ok_or_else(|| RunError::InvalidAction("unknown output".into()))?;
                    owner
                        .choose(&mut ctx, node_guid, &pin)
                        .map_err(|e| RunError::InvalidAction(e.to_string()))?;
                }
                RunAction::PlayStorylet {
                    node_guid,
                    storylet,
                } => {
                    if pending != Some(node_guid) {
                        return Err(RunError::InvalidAction(
                            "storylet selection is not pending".into(),
                        ));
                    }
                    let owner = Self::owner_mut(&mut self.instance, node_guid)
                        .ok_or_else(|| RunError::InvalidAction("unknown node".into()))?;
                    owner.acting_participant = participant;
                    let available = owner
                        .present_deck(&ctx, node_guid)
                        .map_err(|e| RunError::InvalidAction(e.to_string()))?;
                    if !available.contains(&storylet)
                        || !storylet_at_location(content, ctx.state, participant, storylet)
                    {
                        return Err(RunError::InvalidAction("storylet is not eligible".into()));
                    }
                    let entry = ctx
                        .dispatcher
                        .storylet(storylet)
                        .ok_or_else(|| RunError::InvalidAction("unknown storylet".into()))?
                        .payload_node_guid;
                    let hub_instance_id = owner.instance_id;
                    let local = owner.asset.node(entry).is_some();
                    let scene_instance_id = if local {
                        hub_instance_id
                    } else {
                        self.instance.instance_id
                    };
                    let scene_owner =
                        Self::instance_by_id_mut(&mut self.instance, scene_instance_id)
                            .ok_or_else(|| {
                                RunError::Engine("storylet instance disappeared".into())
                            })?;
                    scene_owner.acting_participant = participant;
                    let invocation = self.next_invocation;
                    self.next_invocation = self
                        .next_invocation
                        .checked_add(1)
                        .ok_or_else(|| RunError::Engine("invocation id exhausted".into()))?;
                    scene_owner
                        .enter_storylet_invocation(entry, invocation)
                        .map_err(|e| RunError::Engine(e.to_string()))?;
                    self.selections.push(PendingSelection {
                        hub: node_guid,
                        storylet,
                        participant,
                        hub_instance_id,
                        invocation,
                    });
                    self.storylet = storylet;
                }
                RunAction::Topic { node_guid, edge_id } => {
                    if pending != Some(node_guid) {
                        return Err(RunError::InvalidAction(
                            "conversation is not pending".into(),
                        ));
                    }
                    let owner = Self::owner_mut(&mut self.instance, node_guid)
                        .ok_or_else(|| RunError::InvalidAction("unknown node".into()))?;
                    owner.acting_participant = participant;
                    let edge = owner
                        .asset
                        .node(node_guid)
                        .and_then(|d| match &d.kind {
                            NodeKind::WaypointConversation { graph, .. } => {
                                graph.edges.get(edge_id as usize).map(|e| e.edge_id.clone())
                            }
                            _ => None,
                        })
                        .ok_or_else(|| RunError::InvalidAction("unknown topic".into()))?;
                    owner
                        .divert_topic(&mut ctx, node_guid, &edge)
                        .map_err(|e| RunError::InvalidAction(e.to_string()))?;
                }
                RunAction::Move { to } if !content.connections.is_empty() => {
                    let option = crate::chrono_space::moves_for(ctx.state, content, participant)
                        .into_iter()
                        .find(|m| m.to == to)
                        .ok_or_else(|| {
                            RunError::InvalidAction(
                                "destination is not a connected location".into(),
                            )
                        })?;
                    if !option.enabled {
                        return Err(RunError::InvalidAction(
                            "that connection is closed right now".into(),
                        ));
                    }
                    let mut delta = BijectiveDelta::default();
                    ctx.state.apply_move(participant, Some(to), &mut delta);
                    self.pending_deltas.push(delta);
                }
                RunAction::Move { to } => {
                    let current = ctx.state.active_location(participant).ok_or_else(|| {
                        RunError::InvalidAction("participant has no location".into())
                    })?;
                    let source = ctx.state.vertices.iter().find(|v| {
                        v.layers
                            .contains(&crate::chrono_state::GraphLayer::Location)
                            && v.entity_index == Some(current)
                    });
                    let destination = ctx.state.vertices.iter().find(|v| {
                        v.layers
                            .contains(&crate::chrono_state::GraphLayer::Location)
                            && v.entity_index == Some(to)
                    });
                    let connected = source.zip(destination).is_some_and(|(a, b)| {
                        ctx.state.edges.iter().any(|edge| {
                            edge.relation_type == "connected"
                                && edge.source_id == a.vertex_id
                                && edge.target_id == b.vertex_id
                        })
                    });
                    if !connected {
                        return Err(RunError::InvalidAction(
                            "destination is not a connected location".into(),
                        ));
                    }
                    let mut delta = BijectiveDelta::default();
                    ctx.state.apply_move(participant, Some(to), &mut delta);
                    self.pending_deltas.push(delta);
                }
                RunAction::Transfer {
                    to,
                    resource,
                    amount,
                } => {
                    let delta = transfer_resource(ctx.state, participant, to, resource, amount)?;
                    self.pending_deltas.push(delta);
                }
                RunAction::Tell { to, fact } => {
                    if ctx.state.active_location(participant).is_none()
                        || ctx.state.active_location(participant) != ctx.state.active_location(to)
                    {
                        return Err(RunError::InvalidAction(
                            "telling requires co-location".into(),
                        ));
                    }
                    if ctx.state.knowledge.knows(participant, fact).is_none() {
                        return Err(RunError::InvalidAction(
                            "teller does not know that fact".into(),
                        ));
                    }
                    let mut delta = BijectiveDelta::default();
                    ctx.state.apply_learn(
                        crate::chrono_participants::KnowledgeRow {
                            holder: to,
                            fact,
                            kind: crate::chrono_participants::KnowKind::Told,
                            source_event: 0,
                            told_by: Some(participant),
                        },
                        &mut delta,
                    );
                    self.pending_deltas.push(delta);
                }
                RunAction::Wait => {}
            }
            self.auto_advance()?;
            Ok(())
        })();
        result?;
        let stalled = None;
        self.stalled = stalled.clone();
        let (mut notes, slot_advanced) = self.spend_action(content, participant, &action);
        let is_human = self.world.participants.humans().any(|h| h == participant);
        let rule_plays = if is_human && (content.clock.is_none() || slot_advanced) {
            let (plays, failures) = self.rule_pass(content);
            notes.extend(failures);
            plays
        } else {
            Vec::new()
        };
        if self.rewound {
            let steps = self.branches[self.branch].steps[..self.current_step as usize].to_vec();
            let snapshots = self.snapshots[self.branch][..=self.current_step as usize].to_vec();
            let id = self.branches.len() as u32;
            self.branches.push(BranchView { id, steps });
            self.snapshots.push(snapshots);
            self.branch = id as usize;
            self.rewound = false;
        }
        self.current_step += 1;
        let step = RunStep {
            index: self.current_step,
            branch: self.branch as u32,
            participant,
            action: action.clone(),
            label: format!("{action:?}"),
            notes,
            rule_plays,
        };
        self.branches[self.branch].steps.push(step);
        Ok((self.current_step, stalled))
    }
    fn spend_action(
        &mut self,
        content: &RunContent,
        participant: PartIx,
        action: &RunAction,
    ) -> (Vec<String>, bool) {
        let Some(state) = self.world.clock.as_mut() else {
            return (Vec::new(), false);
        };
        if let Some(left) = state.actions_left.get_mut(participant as usize) {
            *left = if matches!(action, RunAction::Wait) {
                0
            } else {
                left.saturating_sub(1)
            };
        }
        let all_done = self
            .world
            .participants
            .humans()
            .all(|h| state.actions_left.get(h as usize).copied().unwrap_or(0) == 0);
        if !all_done {
            return (Vec::new(), false);
        }
        let slot_before = self.world.clock.as_ref().map(|c| c.slot);
        let mut delta = BijectiveDelta::default();
        let name = |id: u16| {
            content
                .entity_names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| id.to_string())
        };
        let events = crate::chrono_space::advance_slot(&mut self.world, content, &mut delta);
        let notes = events
            .into_iter()
            .map(|event| {
                let who = self
                    .world
                    .participants
                    .keys
                    .get(event.participant as usize)
                    .cloned()
                    .unwrap_or_default();
                match event.to {
                    Some(to) => format!(
                        "{who} is driven from {} back to {}",
                        name(event.from),
                        name(to)
                    ),
                    None => format!("{who} is stranded at {}", name(event.from)),
                }
            })
            .collect();
        let advanced = self.world.clock.as_ref().map(|c| c.slot) != slot_before;
        (notes, advanced)
    }

    fn rule_pass(&mut self, content: &RunContent) -> (Vec<RulePlay>, Vec<String>) {
        let mut plays = Vec::new();
        let mut failures = Vec::new();
        let participants = self.world.participants.len() as PartIx;
        for p in 0..participants {
            if !matches!(
                self.world.participants.controller[p as usize],
                crate::chrono_participants::Controller::Rule
            ) {
                continue;
            }
            let storylet = match self.next_rule_storylet(content, p) {
                Ok(Some(storylet)) => storylet,
                Ok(None) => continue,
                Err(error) => {
                    failures.push(format!(
                        "rule participant {p} eligibility failed: {error:?}"
                    ));
                    continue;
                }
            };
            let before_rule = self.world.clone();
            match self.play_rule_storylet(content, p, storylet) {
                Ok(event) => self.pending_rule_events.push(event),
                Err(error) => {
                    self.world = before_rule;
                    failures.push(format!(
                        "rule participant {p} storylet {storylet} failed: {error:?}"
                    ));
                    continue;
                }
            }
            self.rule_played.push((p, storylet));
            plays.push(RulePlay {
                participant: p,
                storylet: Self::reference(content, storylet),
            });
            if plays.len() >= participants as usize {
                break;
            }
        }
        (plays, failures)
    }
    fn next_rule_storylet(&self, content: &RunContent, p: PartIx) -> Result<Option<u16>, RunError> {
        let location_tags = self
            .world
            .active_location(p)
            .and_then(|id| self.world.entity_tags.get(id as usize));
        let mut best: Option<(i32, u16)> = None;
        for def in &self.dispatcher.storylets {
            if !def.played_by.contains(&p) {
                continue;
            }
            if !def.is_repeatable && self.rule_played.contains(&(p, def.storylet_id)) {
                continue;
            }
            if let Some(mask) = content.storylet_location_tags.get(&def.storylet_id)
                && !mask.is_empty()
                && !location_tags.is_some_and(|tags| tags.intersects(mask))
            {
                continue;
            }
            if !self.dispatcher.is_eligible(def, &self.world) {
                continue;
            }
            if let Some(graph) = &def.precondition_graph {
                let mut world = self.world.clone();
                let ctx = RuntimeContext::with_registries(
                    &mut world,
                    &self.dispatcher,
                    &self.registry,
                    &self.passion_registry,
                );
                if !FlowGraphInstance::evaluate_precondition_graph_for(graph, &ctx, p)
                    .map_err(|error| RunError::Engine(error.to_string()))?
                {
                    continue;
                }
            }
            let better = best.is_none_or(|(priority, id)| {
                def.display_priority > priority
                    || (def.display_priority == priority && def.storylet_id < id)
            });
            if better {
                best = Some((def.display_priority, def.storylet_id));
            }
        }
        Ok(best.map(|(_, id)| id))
    }
    fn play_rule_storylet(
        &mut self,
        content: &RunContent,
        p: PartIx,
        storylet: u16,
    ) -> Result<RuleEventData, RunError> {
        let entry = self
            .dispatcher
            .storylet(storylet)
            .ok_or_else(|| RunError::InvalidAction("unknown storylet".into()))?
            .payload_node_guid;
        let seed = self.run_seed
            ^ (u64::from(storylet) << 16)
            ^ (u64::from(p) << 8)
            ^ self.rule_played.len() as u64;
        let mut scratch = FlowGraphInstance::new(1, content.root_asset.clone(), seed)
            .map_err(|e| RunError::Engine(e.to_string()))?;
        scratch
            .attach_mission_assets(&content.mission_assets, seed)
            .map_err(|e| RunError::Engine(e.to_string()))?;
        scratch.acting_participant = p;
        scratch
            .enter_storylet_invocation(entry, 1)
            .map_err(|e| RunError::Engine(e.to_string()))?;
        let known_before: Vec<(PartIx, u16)> = self
            .world
            .knowledge
            .rows
            .iter()
            .map(|row| (row.holder, row.fact))
            .collect();
        let told_before: Vec<(PartIx, u16)> = self
            .world
            .telling
            .rows
            .iter()
            .map(|row| (row.holder, row.entry))
            .collect();
        let mut ticks = 0;
        loop {
            let active = scratch
                .nodes
                .iter()
                .any(|n| n.state == NodeExecutionState::ActiveLatent);
            if scratch.tokens.is_empty() && !active {
                break;
            }
            if ticks >= 10_000
                || (scratch.tokens.is_empty()
                    && active
                    && ticks > 0
                    && Self::pending_in(&scratch).is_some())
            {
                return Err(RunError::InvalidAction(format!(
                    "rule storylet {storylet} needs an interaction; rule storylets must not contain choices"
                )));
            }
            let mut ctx = RuntimeContext::with_registries(
                &mut self.world,
                &self.dispatcher,
                &self.registry,
                &self.passion_registry,
            );
            scratch
                .tick(&mut ctx, 1000)
                .map_err(|e| RunError::Engine(e.to_string()))?;
            ticks += 1;
        }
        Ok(RuleEventData {
            participant: p,
            node_guid: entry,
            storylet,
            knowledge: self
                .world
                .knowledge
                .rows
                .iter()
                .filter(|row| !known_before.contains(&(row.holder, row.fact)))
                .map(|row| (row.holder, row.fact))
                .collect(),
            tellings: self
                .world
                .telling
                .rows
                .iter()
                .filter(|row| !told_before.contains(&(row.holder, row.entry)))
                .map(|row| (row.holder, row.entry))
                .collect(),
            deltas: scratch
                .history
                .commits
                .iter()
                .skip(1)
                .map(|commit| commit.delta.clone())
                .collect(),
        })
    }
    pub fn stalled(&self) -> Option<RunError> {
        self.stalled.clone()
    }
    pub fn apply_operation(
        &mut self,
        content: &RunContent,
        operation: crate::actions::RunOperation,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        match operation {
            crate::actions::RunOperation::Action {
                authority,
                proposal,
            } => self.propose_checked(content, authority, proposal, true),
            crate::actions::RunOperation::Rewind { authority, request } => {
                self.rewind_checked(authority, request, true)
            }
        }
    }
    pub fn replay_operation(
        &mut self,
        content: &RunContent,
        operation: crate::actions::RunOperation,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        match operation {
            crate::actions::RunOperation::Action {
                authority,
                proposal,
            } => self.propose_checked(content, authority, proposal, false),
            crate::actions::RunOperation::Rewind { authority, request } => {
                self.rewind_checked(authority, request, false)
            }
        }
    }
    pub fn operations(&self) -> &[crate::actions::RunOperation] {
        &self.operations
    }
    pub fn rewind(
        &mut self,
        authority: crate::actions::Authority,
        request: crate::actions::RewindRequest,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        self.rewind_checked(authority, request, true)
    }
    fn rewind_checked(
        &mut self,
        authority: crate::actions::Authority,
        request: crate::actions::RewindRequest,
        enforce_revision: bool,
    ) -> Result<crate::actions::ActionReceipt, crate::actions::ActionRejection> {
        use crate::actions::{ActionReceipt, ActionRejection, Authority, RunOperation};
        let reject = |reason: &str| ActionRejection {
            reason: reason.into(),
        };
        if authority != Authority::Architect {
            return Err(reject("rewind requires Architect authority"));
        }
        let operation = RunOperation::Rewind {
            authority,
            request: request.clone(),
        };
        if let Some(recorded) = self.recorded_receipt(&operation) {
            return recorded;
        }
        let body = serde_json::to_string(&operation).unwrap_or_default();
        if request.idempotency_key.trim().is_empty() {
            return Err(reject("idempotency key is empty"));
        }
        if enforce_revision && request.expected_revision != self.revision {
            return Err(reject("stale revision"));
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| reject("revision overflow"))?;
        let snap = self.snapshots[self.branch]
            .get(request.to_step as usize)
            .cloned()
            .ok_or_else(|| reject("unknown step"))?;
        self.world = snap.world;
        self.instance = snap.instance;
        self.storylet = snap.storylet;
        self.selections = snap.selections;
        self.rule_played = snap.rule_played;
        self.stalled = snap.stalled;
        self.pending_rule_events = snap.pending_rule_events;
        self.revision = revision;
        let logs = self.rewind_logs.get_or_insert_with(|| RewindLogs {
            proposals: self.proposals.clone(),
            event_log: self.event_log.clone(),
            idempotency: BTreeMap::new(),
        });
        self.proposals = logs.proposals[..snap.proposals].to_vec();
        self.event_log = logs.event_log[..snap.event_log].to_vec();
        let current = std::mem::take(&mut self.idempotency);
        let restorable: Vec<_> = std::mem::take(&mut logs.idempotency)
            .into_iter()
            .filter(|(key, _)| !current.contains_key(key))
            .collect();
        let (live, discarded): (BTreeMap<_, _>, BTreeMap<_, _>) = restorable
            .into_iter()
            .chain(current)
            .partition(|(_, (_, receipt))| receipt.step <= request.to_step);
        self.idempotency = live;
        logs.idempotency = discarded;
        self.current_step = request.to_step;
        self.rewound = true;
        let receipt = ActionReceipt {
            event_id: self.event_log.last().map_or(START_EVENT, |event| event.id),
            revision,
            step: request.to_step,
            duplicate: false,
        };
        self.idempotency
            .insert(request.idempotency_key, (body, receipt.clone()));
        self.operations.push(operation);
        Ok(receipt)
    }
    pub fn why_not(
        &self,
        content: &RunContent,
        participant: PartIx,
        limit: usize,
    ) -> Vec<NearMiss> {
        content
            .dispatcher
            .storylets
            .iter()
            .filter(|d| d.played_by.is_empty() || d.played_by.contains(&participant))
            .filter(
                |d| match content.storylet_location_tags.get(&d.storylet_id) {
                    None => true,
                    Some(mask) if mask.is_empty() => true,
                    Some(mask) => self
                        .world
                        .active_location(participant)
                        .and_then(|id| self.world.entity_tags.get(id as usize))
                        .is_some_and(|tags| tags.intersects(mask)),
                },
            )
            .filter_map(|d| {
                let mut reason =
                    content
                        .dispatcher
                        .explain_ineligible(d, &self.world, &content.registry);
                if reason.is_none()
                    && let Some(graph) = &d.precondition_graph
                {
                    let mut world = self.world.clone();
                    let ctx = RuntimeContext::with_registries(
                        &mut world,
                        &content.dispatcher,
                        &content.registry,
                        &content.passion_registry,
                    );
                    match FlowGraphInstance::evaluate_precondition_graph_for(
                        graph,
                        &ctx,
                        participant,
                    ) {
                        Err(error) => {
                            reason = Some(format!("precondition evaluation failed: {error}"))
                        }
                        Ok(false) => {
                            reason = graph.nodes.iter().find_map(|node| match node.kind {
                                NodeKind::Knows {
                                    holder,
                                    fact,
                                    confirmed_only,
                                } => {
                                    let holder = match holder {
                                        crate::chrono_runtime::HolderRef::Acting => participant,
                                        crate::chrono_runtime::HolderRef::Participant(p) => p,
                                    };
                                    let known =
                                        self.world.knowledge.knows(holder, fact).is_some_and(|r| {
                                            !confirmed_only || r.kind.is_confirmed()
                                        });
                                    if known {
                                        None
                                    } else {
                                        let name = content
                                            .registry
                                            .tag(fact)
                                            .unwrap_or("unknown")
                                            .strip_prefix("fact.")
                                            .unwrap_or("unknown")
                                            .replace(['_', '.'], " ");
                                        Some(format!("needs fact \"{name}\""))
                                    }
                                }
                                _ => None,
                            });
                            if reason.is_none() {
                                reason = Some("needs another condition".into());
                            }
                        }
                        Ok(true) => {}
                    }
                }
                reason.map(|reason| NearMiss {
                    storylet: Self::reference(content, d.storylet_id),
                    reason: reason.chars().take(120).collect(),
                })
            })
            .take(limit)
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectView {
    pub knows: Vec<KnowRowView>,
    pub world_changes: Vec<ChangeView>,
    pub chronicle: Vec<ChronicleRowView>,
    pub advanced: AdvancedView,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowRowView {
    pub fact: String,
    pub kind: crate::chrono_participants::KnowKind,
    pub confirmed: bool,
    pub source_step: Option<u32>,
    pub source_event: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeView {
    pub event_id: u32,
    pub delta: BijectiveDelta,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChronicleRowView {
    pub key: String,
    pub label: String,
    pub place: Option<String>,
    pub story_time: i64,
    pub told: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedView {
    pub run_seed: u64,
    pub content_revision: u64,
    pub node_guid: Option<u32>,
    pub interaction: Option<String>,
}
impl RunKernel {
    pub fn step_of_event(&self, event: u32) -> Option<u32> {
        if event == START_EVENT {
            return Some(0);
        }
        self.event_log
            .iter()
            .find(|row| row.id == event)
            .map(|row| row.step)
    }
    pub fn inspect(&self, content: &RunContent, participant: PartIx) -> InspectView {
        let knows = self
            .world
            .knowledge
            .rows_for(participant)
            .iter()
            .map(|r| KnowRowView {
                fact: content
                    .registry
                    .tag(r.fact)
                    .unwrap_or("unknown")
                    .to_string(),
                kind: r.kind,
                confirmed: r.kind.is_confirmed(),
                source_step: self.step_of_event(r.source_event),
                source_event: r.source_event,
            })
            .collect();
        let chronicle = content
            .chronicle
            .entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| ChronicleRowView {
                key: entry.key.clone(),
                label: entry.label.clone(),
                place: entry
                    .location
                    .and_then(|id| content.entity_names.get(&id).cloned()),
                story_time: entry.story_time,
                told: self.world.telling.told_number(participant, ix as u16),
            })
            .collect();
        let world_changes = self
            .event_log
            .iter()
            .filter(|event| event.step == self.current_step && event.step != 0)
            .flat_map(|event| {
                event.deltas.iter().cloned().map(move |delta| ChangeView {
                    event_id: event.id,
                    delta,
                })
            })
            .collect();
        let node_guid = self.pending();
        InspectView {
            knows,
            world_changes,
            chronicle,
            advanced: AdvancedView {
                run_seed: self.run_seed,
                content_revision: content.content_revision,
                node_guid,
                interaction: node_guid
                    .and_then(|n| Self::owner(&self.instance, n))
                    .and_then(|i| i.asset.node(node_guid?))
                    .map(|n| format!("{:?}", n.kind)),
            },
        }
    }
}
