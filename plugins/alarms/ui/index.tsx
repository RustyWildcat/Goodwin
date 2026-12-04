import { createMemo, createSignal, For, Show } from "solid-js";
import { EmptyState, InlineError, StatusIndicator } from "../../../web/src/components/ui-kit/Feedback";
import { createActionConfirmation } from "../../../web/src/components/ui-kit/confirmAction";
import { livePlugin } from "../../../web/src/helpers/plugin-live";
import type { PluginContext } from "../../../web/src/helpers/plugins";
import { words } from "./words";

interface Alarm {
  id: number;
  time: string;
  name: string | null;
  timeZone: string;
  weekdays: number[];
  date: string | null;
  nextAt: number | null;
  snoozedUntil: number | null;
  ringUntil: number | null;
}

interface Snapshot {
  clockReady: boolean;
  timeZone: string | null;
  alarms: Alarm[];
}

function active(alarm: Alarm) {
  return alarm.nextAt !== null || alarm.snoozedUntil !== null || alarm.ringUntil !== null;
}

function upcoming(alarm: Alarm) {
  return alarm.ringUntil !== null ? 0 : Math.min(alarm.nextAt ?? Infinity, alarm.snoozedUntil ?? Infinity);
}

function formatUpcoming(language: PluginContext["language"], value: number, timeZone: string) {
  const options = { dateStyle: "medium", timeStyle: "short" } as const;
  try {
    return new Intl.DateTimeFormat(language, { ...options, timeZone }).format(value);
  } catch {
    return new Intl.DateTimeFormat(language, { ...options, timeZone: "UTC" }).format(value) + " UTC";
  }
}

function AlarmForm(props: {
  alarm?: Alarm;
  clockReady: boolean;
  busy: boolean;
  timeZone: string;
  text: (typeof words)[keyof typeof words];
  save: (schedule: { time: string; name: string; timeZone: string; weekdays: number[]; when?: string }) => void;
  cancel?: () => void;
}) {
  const text = props.text;
  const [weekdays, setWeekdays] = createSignal(props.alarm?.weekdays ?? []);
  const [date, setDate] = createSignal(props.alarm?.date ?? "");
  return <gw-surface class="alarms-form-card">
    <h2>{props.alarm ? text.editing : text.newAlarm}</h2>
    <form class="alarms-form" onSubmit={event => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      props.save({
        time: String(data.get("time") ?? ""), name: String(data.get("name") ?? ""),
        timeZone: String(data.get("timeZone") ?? ""), weekdays: weekdays(),
        when: weekdays().length === 0 && date() ? date() : undefined,
      });
    }}>
      <label class="gw-field">
        <span class="gw-field-label">{text.time}</span>
        <input class="gw-control" type="time" name="time" required value={props.alarm?.time ?? "07:00"} />
      </label>
      <label class="gw-field">
        <span class="gw-field-label">{text.name}</span>
        <input class="gw-control" name="name" maxlength={64} value={props.alarm?.name ?? ""} />
      </label>
      <fieldset class="alarms-days">
        <legend class="gw-field-label">{text.repeat}</legend>
        <div class="alarms-day-buttons">
          <For each={text.days}>{(day, index) => {
            const number = () => index() + 1;
            const selected = () => weekdays().includes(number());
            return <button type="button" class="gw-button" data-variant={selected() ? "primary" : "secondary"}
              aria-pressed={selected() ? "true" : "false"} aria-label={text.fullDays[index()]}
              onClick={() => { setWeekdays(days => selected() ? days.filter(day => day !== number()) : [...days, number()]); }}>
              {day}
            </button>;
          }}</For>
        </div>
      </fieldset>
      <label class="gw-field">
        <span class="gw-field-label">{text.timeZone}</span>
        <input class="gw-control" name="timeZone" required maxlength={64} spellcheck={false}
          value={props.alarm?.timeZone ?? props.timeZone} />
      </label>
      <Show when={weekdays().length === 0}>
        <label class="gw-field">
          <span class="gw-field-label">{text.date}</span>
          <input class="gw-control" type="date" name="date" value={date()}
            onInput={event => setDate(event.currentTarget.value)} />
        </label>
      </Show>
      <div class="alarms-form-actions">
        <button class="gw-button" data-variant="primary" type="submit" disabled={props.busy || !props.clockReady}>
          {props.alarm ? text.save : text.add}
        </button>
        <Show when={props.cancel}><button class="gw-button" type="button" onClick={() => props.cancel?.()}>{text.cancel}</button></Show>
      </div>
    </form>
  </gw-surface>;
}

export default function AlarmsPage(props: PluginContext) {
  const text = words[props.language];
  const feed = livePlugin<Snapshot>(props.request, "/alarms");
  const confirm = createActionConfirmation();
  const [editing, setEditing] = createSignal<Alarm>();
  const [notice, setNotice] = createSignal("");
  let editor!: HTMLDivElement;
  const alarms = createMemo(() => [...(feed.data()?.alarms ?? [])].sort((a, b) => upcoming(a) - upcoming(b) || a.time.localeCompare(b.time)));
  const zone = () => feed.data()?.timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
  const change = async (path: string, body: unknown) => {
    setNotice("");
    return feed.act(path, body);
  };
  const repeat = (days: number[]) => {
    const key = days.join(",");
    if (!key) return text.once;
    if (key === "1,2,3,4,5,6,7") return text.daily;
    if (key === "1,2,3,4,5") return text.weekdays;
    if (key === "6,7") return text.weekend;
    return days.map(day => text.days[day - 1]).join(", ");
  };

  return <div class="alarms-page gw-stack">
    <Show when={feed.error()}><InlineError>{text.failed}</InlineError></Show>
    <Show when={feed.actionError()}>{code => <InlineError>{
      Object.hasOwn(text.errors, code()) ? text.errors[code() as keyof typeof text.errors] : text.errors.internal
    }</InlineError>}</Show>
    <div role="status">
      <Show when={notice()}>{message => <StatusIndicator tone="success">{message()}</StatusIndicator>}</Show>
      <Show when={feed.data()?.clockReady === false}><StatusIndicator tone="pending">{text.syncing}</StatusIndicator></Show>
    </div>
    <section class="alarms-list">
      <h2>{text.schedule}</h2>
      <Show when={feed.data()} fallback={<Show when={!feed.error()}><StatusIndicator tone="pending">{text.loading}</StatusIndicator></Show>}>
        <Show when={alarms().length} fallback={<EmptyState>{text.empty}</EmptyState>}>
          <ul>
            <For each={alarms()} keyed={alarm => alarm.id}>{alarm => {
              const label = () => [alarm().name || text.unnamed, alarm().time].join(" · ");
              return <li><gw-surface class="alarms-row">
                <div class="alarms-reading">
                  <gw-text kind="code" metrics="custom" class="alarms-time"><time datetime={alarm().time}>{alarm().time}</time></gw-text>
                  <span>{alarm().name || text.unnamed}</span>
                  <gw-text kind="caption">{repeat(alarm().weekdays)} · {alarm().timeZone}</gw-text>
                  <Show when={alarm().ringUntil !== null}><StatusIndicator tone="pending">{text.ringing}</StatusIndicator></Show>
                  <Show when={alarm().snoozedUntil}>{until => <gw-text kind="caption">
                    {text.snoozed} {formatUpcoming(props.language, until(), alarm().timeZone)}
                  </gw-text>}</Show>
                  <Show when={alarm().nextAt}>{next => <gw-text kind="caption">
                    {formatUpcoming(props.language, next(), alarm().timeZone)}
                  </gw-text>}</Show>
                  <Show when={!active(alarm())}><gw-text kind="caption">{text.off}</gw-text></Show>
                </div>
                <button class="gw-switch" type="button" role="switch" aria-label={label()} aria-checked={active(alarm()) ? "true" : "false"}
                  disabled={feed.busy() || (!active(alarm()) && !feed.data()?.clockReady)}
                  onClick={() => void change("/enable", { id: alarm().id, enabled: !active(alarm()) })}>
                  <span class="gw-switch-track"></span>
                </button>
                <div class="alarms-row-actions">
                  <Show when={alarm().ringUntil !== null} fallback={<>
                    <button class="gw-button" data-variant="quiet" type="button" disabled={feed.busy()} onClick={() => {
                      setEditing(alarm());
                      editor.focus();
                    }}>{text.edit}</button>
                    <button class="gw-button" data-variant="quiet" type="button" disabled={feed.busy()}
                      onClick={async () => {
                        const id = alarm().id;
                        if (await confirm(text.removeQuestion, text.remove, text.cancel, label())) {
                          if (await change("/remove", { id }) && editing()?.id === id) setEditing(undefined);
                        }
                      }}>{text.remove}</button>
                  </>}>
                    <button class="gw-button" data-variant="primary" type="button" disabled={feed.busy()}
                      onClick={() => void change("/stop", { id: alarm().id })}>{text.stop}</button>
                    <button class="gw-button" type="button" disabled={feed.busy() || !feed.data()?.clockReady}
                      onClick={() => void change("/snooze", { id: alarm().id })}>{text.snooze}</button>
                  </Show>
                </div>
              </gw-surface></li>;
            }}</For>
          </ul>
        </Show>
      </Show>
    </section>
    <div ref={editor} tabindex={-1}>
      <Show when={editing()} keyed fallback={<AlarmForm text={text} busy={feed.busy()} clockReady={!!feed.data()?.clockReady}
        timeZone={zone()} save={async schedule => { if (await change("/alarms", schedule)) setNotice(text.created); }} />}>
        {alarm => <AlarmForm text={text} alarm={alarm} busy={feed.busy()} clockReady={!!feed.data()?.clockReady} timeZone={zone()}
          cancel={() => setEditing(undefined)} save={async schedule => {
            if (await change("/update", { id: alarm.id, schedule })) {
              setEditing(undefined);
              setNotice(text.updated);
            }
          }} />}
      </Show>
    </div>
  </div>;
}
