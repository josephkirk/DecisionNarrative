import { reactive } from "vue";
import { ApiError, StudioApi, type RunsApi } from "../api.ts";
import type {
  InspectView, NearMiss, RunAction, RunEnvelope, RunEventView, RunReloadResult, RunStartInput,
} from "../contracts.ts";
import { choiceForKey, hasClock, humanParticipants, moveForKey } from "../runModel.ts";

export type { RunsApi };

export interface PlayState {
  runId: string | null;
  envelope: RunEnvelope | null;
  activeParticipant: number;
  inspectOpen: boolean;
  inspectTab: "knows" | "world" | "story";
  inspect: InspectView | null;
  causal: { target: number; events: RunEventView[] } | null;
  whyOpen: boolean;
  nearMisses: NearMiss[];
  busy: boolean;
  error: string | null;
  reloadNote: string | null;
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export function usePlay(api: RunsApi = StudioApi.runs) {
  const state = reactive<PlayState>({
    runId: null, envelope: null, activeParticipant: 0, inspectOpen: false, inspectTab: "knows",
    inspect: null, causal: null, whyOpen: false, nearMisses: [], busy: false, error: null, reloadNote: null,
  });
  let awaitingMove = false;
  let pending: { intent: string; key: string } | null = null;

  async function guarded(op: () => Promise<void>): Promise<void> {
    if (state.busy) return;
    state.busy = true;
    state.error = null;
    try {
      await op();
    } catch (e) {
      state.error = message(e);
    } finally {
      state.busy = false;
    }
  }

  async function refreshPanels(): Promise<void> {
    if (!state.runId) return;
    if (state.whyOpen) state.nearMisses = (await api.whyNot(state.runId, state.activeParticipant)).nearMisses;
    state.causal = null;
    if (state.inspectOpen) state.inspect = await api.inspect(state.runId, state.activeParticipant);
  }

  async function adopt(envelope: RunEnvelope): Promise<void> {
    state.envelope = envelope;
    state.runId = envelope.id;
    await refreshPanels();
  }

  function currentRevision(): number {
    return state.envelope?.revision ?? 0;
  }

  async function start(input: RunStartInput): Promise<void> {
    await guarded(async () => {
      state.reloadNote = null;
      state.activeParticipant = 0;
      await adopt(await api.start(input));
    });
  }

  async function open(runId: string): Promise<void> {
    await guarded(async () => {
      state.reloadNote = null;
      state.activeParticipant = 0;
      state.runId = runId;
      await adopt(await api.view(runId, 0));
    });
  }

  function keyFor(intent: string): string {
    if (pending?.intent !== intent) pending = { intent, key: crypto.randomUUID() };
    return pending.key;
  }

  async function resync(id: string, error: ApiError): Promise<Error> {
    try {
      await adopt(await api.view(id, state.activeParticipant));
    } catch {
      return error;
    }
    const next = state.envelope?.stale
      ? "The content changed; reload the run to continue."
      : "The run changed elsewhere; showing its latest state.";
    return new ApiError(`${error.message}. ${next}`, error.status, error.issues);
  }

  async function mutate(id: string, intent: string, send: (key: string) => Promise<RunEnvelope>): Promise<void> {
    await guarded(async () => {
      let envelope: RunEnvelope;
      try {
        envelope = await send(keyFor(intent));
      } catch (e) {
        if (!(e instanceof ApiError)) throw e;
        pending = null;
        throw e.status === 409 ? await resync(id, e) : e;
      }
      pending = null;
      await adopt(envelope);
    });
  }

  async function act(action: RunAction): Promise<void> {
    const id = state.runId;
    if (!id) return;
    const participant = state.activeParticipant;
    const revision = currentRevision();
    const intent = JSON.stringify(["act", id, participant, action, revision]);
    await mutate(id, intent, (key) => api.act(id, participant, action, revision, key));
  }

  async function rewind(step: number): Promise<void> {
    const id = state.runId;
    if (!id) return;
    const revision = currentRevision();
    const intent = JSON.stringify(["rewind", id, step, revision]);
    await mutate(id, intent, (key) => api.rewind(id, step, revision, key));
  }

  async function undo(): Promise<void> {
    const step = state.envelope?.view.currentStep ?? 0;
    if (step > 0) await rewind(step - 1);
  }

  async function reload(): Promise<void> {
    const id = state.runId;
    if (!id) return;
    await guarded(async () => {
      let result: RunReloadResult;
      try {
        result = await api.reload(id, currentRevision());
      } catch (e) {
        throw e instanceof ApiError && e.status === 409 ? await resync(id, e) : e;
      }
      state.reloadNote = !("replayed" in result)
        ? "Run is already current"
        : result.divergedAt === null
          ? `Replayed ${result.replayed} steps; no divergence`
          : `Replayed ${result.replayed} steps; diverged at step ${result.divergedAt}`;
      await adopt(result);
    });
  }

  async function toggleWhy(): Promise<void> {
    state.whyOpen = !state.whyOpen;
    if (!state.whyOpen || !state.runId) return;
    try {
      state.nearMisses = (await api.whyNot(state.runId, state.activeParticipant)).nearMisses;
    } catch (e) {
      state.error = message(e);
    }
  }

  function toggleInspect(): void {
    state.inspectOpen = !state.inspectOpen;
    if (!state.inspectOpen || !state.runId) return;
    api.inspect(state.runId, state.activeParticipant).then(
      (inspect) => { state.inspect = inspect; },
      (e) => { state.error = message(e); },
    );
  }

  async function setInspectTab(tab: PlayState["inspectTab"]): Promise<void> {
    state.inspectTab = tab;
    state.causal = null;
    if (!state.runId) return;
    try {
      state.inspect = await api.inspect(state.runId, state.activeParticipant);
    } catch (e) {
      state.error = message(e);
    }
  }

  async function explain(event: number): Promise<void> {
    if (!state.runId) return;
    if (event === 0) {
      state.causal = { target: 0, events: [] };
      return;
    }
    try {
      state.causal = { target: event, events: await api.explain(state.runId, event) };
    } catch (e) {
      state.error = message(e);
    }
  }

  function setParticipant(id: number): void {
    const count = state.envelope?.view.participants.length ?? 0;
    if (!state.runId || id < 0 || id >= count) return;
    state.activeParticipant = id;
    api.view(state.runId, id).then(
      (envelope) => {
        if (id === state.activeParticipant) void adopt(envelope);
      },
      (e) => { state.error = message(e); },
    );
  }

  function nextParticipant(dir: 1 | -1): void {
    const humans = state.envelope ? humanParticipants(state.envelope.view) : [];
    if (humans.length < 2) return;
    const at = humans.findIndex((p) => p.id === state.activeParticipant);
    const next = humans[(at + dir + humans.length) % humans.length];
    setParticipant(next.id);
  }

  async function onKey(e: { key: string; ctrlKey: boolean; shiftKey?: boolean }): Promise<void> {
    const view = state.envelope?.view;
    if (e.ctrlKey) {
      if (e.key.toLowerCase() === "z") await undo();
      return;
    }
    if (!view) return;
    if (awaitingMove) {
      awaitingMove = false;
      const move = /^[1-9]$/.test(e.key) ? moveForKey(view, Number(e.key)) : null;
      if (move) await act(move);
      return;
    }
    const key = e.key.toLowerCase();
    if (e.key === "Escape") {
      if (state.inspectOpen) state.inspectOpen = false;
      else if (state.whyOpen) state.whyOpen = false;
    } else if (key === "g") awaitingMove = true;
    else if (key === "?") await toggleWhy();
    else if (key === "i") toggleInspect();
    else if (key === "e") {
      if (hasClock(view)) await act({ kind: "wait" });
    } else if (e.key === "Tab") nextParticipant(e.shiftKey ? -1 : 1);
    else if (key === "[") nextParticipant(-1);
    else if (key === "]") nextParticipant(1);
    else {
      const choice = choiceForKey(view, e.key);
      if (choice) await act(choice);
    }
  }

  return {
    state, start, open, act, rewind, undo, reload, toggleWhy, toggleInspect, setInspectTab, explain, setParticipant, nextParticipant, onKey,
  };
}
