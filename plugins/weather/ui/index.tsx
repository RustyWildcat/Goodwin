import { createMemo, createSignal, For, onSettled, Show } from "solid-js";
import type { PluginContext } from "../../../web/src/helpers/plugins";

type Condition = Record<"ru" | "en", string>;
interface Forecast {
  location: string;
  timezone: string;
  current: { time: string; temperature_2m: number; apparent_temperature: number | null; wind_speed_10m: number | null };
  condition: Condition | null;
  days: { date: string; low_c: number | null; high_c: number | null; precipitation_chance_pct: number | null; condition: Condition | null }[];
}

const copy = {
  ru: {
    location: "Город", today: "Сегодня", tomorrow: "Завтра", observations: "Текущие условия",
    feels: "Ощущается как", wind: "Ветер", ms: "м/с", days: "Прогноз на неделю", open: "Прогноз", rain: "Вероятность осадков",
    loading: "Загружаем прогноз…", refresh: "Обновить", city: "Выберите город для прогноза в настройках.",
    noMatch: "Проверьте название в настройках.", settings: "Настройки погоды",
    cityTitle: "Укажите домашний город", cityNotFound: "Город не найден", rateTitle: "Лимит запросов",
    errorTitle: "Прогноз недоступен", lastReading: "Последние данные от",
    failed: "Не удалось загрузить прогноз.", limited: "Сервис погоды просит повторить запрос позже.",
  },
  en: {
    location: "City", today: "Today", tomorrow: "Tomorrow", observations: "Current conditions",
    feels: "Feels like", wind: "Wind", ms: "m/s", days: "Weekly forecast", open: "Forecast", rain: "Precipitation chance",
    loading: "Loading forecast…", refresh: "Refresh", city: "Select your home city in Weather settings.",
    noMatch: "Check the name in settings.", settings: "Weather settings",
    cityTitle: "Choose a city", cityNotFound: "City not found", rateTitle: "Request limit reached",
    errorTitle: "Forecast unavailable", lastReading: "Last reading from",
    failed: "Could not load the forecast.", limited: "The weather service is busy. Try again later.",
  },
};

function WeatherView(context: PluginContext, compact: boolean) {
  const { language, request } = context;
  const t = copy[language];
  const [forecast, setForecast] = createSignal<Forecast>();
  const [error, setError] = createSignal("");
  const [loading, setLoading] = createSignal(true);
  const isCityError = (code: string) => ["city_required", "invalid_city", "city_not_found"].includes(code);
  const cityError = () => isCityError(error());
  const number = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });
  const temp = (value: number | null) => value == null ? "—" : number.format(Math.round(value)) + "°";
  const weekday = new Intl.DateTimeFormat(language, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short" });
  const today = createMemo(() => {
    const data = forecast();
    if (!data) return;
    try {
      const parts = new Intl.DateTimeFormat("en", { timeZone: data.timezone, year: "numeric", month: "numeric", day: "numeric" }).formatToParts();
      const part = (key: string) => Number(parts.find(p => p.type === key)?.value);
      return Date.UTC(part("year"), part("month") - 1, part("day"));
    } catch { return; }
  });
  function dayLabel(date: string) {
    const midnight = Date.parse(date + "T00:00:00Z");
    if (!Number.isFinite(midnight)) return date;
    const relative = midnight - (today() ?? NaN);
    if (relative === 0) return t.today;
    if (relative === 86_400_000) return t.tomorrow;
    return weekday.format(midnight);
  }
  let stopped = false;
  let fetching = false;

  async function refresh() {
    if (fetching) return;
    fetching = true;
    setLoading(true);
    try {
      const result = await request<Forecast>("/forecast");
      if (!stopped) { setForecast(result); setError(""); }
    } catch (cause) {
      if (!stopped) {
        const code = cause instanceof Error && "code" in cause ? cause.code : undefined;
        const reason = typeof code === "string" ? code : "weather_unavailable";
        setError(reason);
        if (isCityError(reason)) setForecast(undefined);
      }
    } finally {
      fetching = false;
      if (!stopped) setLoading(false);
    }
  }

  onSettled(() => {
    void refresh();
    const timer = window.setInterval(() => { if (!document.hidden) void refresh(); }, 600_000);
    return () => { stopped = true; window.clearInterval(timer); };
  });

  return <div class="weather-view">
    <Show when={loading()}><gw-surface class="weather-feedback" tone="pending"><gw-status tone="pending" data-prominent="" role="status">{t.loading}</gw-status></gw-surface></Show>
    <Show when={!loading() && cityError()}><gw-surface class="weather-feedback" tone="subtle">
      <gw-status tone="neutral" data-prominent="">{error() === "city_required" ? t.cityTitle : t.cityNotFound}</gw-status>
      <span>{error() === "city_required" ? t.city : t.noMatch}</span>
    </gw-surface></Show>
    <Show when={!loading() && error() && !cityError()}><gw-inline-error class="weather-feedback" role="alert">
      <gw-status tone="error" data-prominent="">{error() === "rate_limited" ? t.rateTitle : t.errorTitle}</gw-status>
      <span>{error() === "rate_limited" ? t.limited : t.failed}</span>
      <Show when={forecast()}>{last => <small>{t.lastReading} <time datetime={last().current.time}>{last().current.time.replace("T", " ")}</time> · {last().timezone}</small>}</Show>
    </gw-inline-error></Show>
    <Show when={forecast()}>{data => <>
      <Show when={compact} fallback={<>
        <gw-surface class="weather-current">
          <gw-text class="weather-city-label" kind="caption">{t.location}</gw-text>
          <strong class="weather-city">{data().location}</strong>
          <div><strong class="weather-temperature">{temp(data().current.temperature_2m)}C</strong>
            <Show when={data().condition?.[language]}>{condition => <span> · {condition()}</span>}</Show>
          </div>
        </gw-surface>
        <h2>{t.days}</h2>
        <ul class="weather-days"><For each={data().days} keyed={day => day.date}>{day => <li><gw-surface class="weather-day">
          <time datetime={day().date} title={day().date}>{dayLabel(day().date)}</time>
          <div><strong>{temp(day().low_c)} / {temp(day().high_c)}</strong>
            <span> · {day().condition?.[language] ?? "—"}</span><br />
            <small>{t.rain} {day().precipitation_chance_pct ?? "—"}{day().precipitation_chance_pct == null ? "" : "%"}</small>
          </div>
        </gw-surface></li>}</For></ul>
        <gw-disclosure><details><summary>{t.observations}</summary><div class="weather-details">
          <Show when={data().current.apparent_temperature != null}><span>{t.feels} {temp(data().current.apparent_temperature)}</span></Show>
          <Show when={data().current.wind_speed_10m != null}><span>{t.wind} {number.format(data().current.wind_speed_10m!)} {t.ms}</span></Show>
          <small><time datetime={data().current.time}>{data().current.time.replace("T", " ")}</time> · {data().timezone}</small>
        </div></details></gw-disclosure>
      </>}>
        <div class="weather-summary">
          <gw-text kind="caption">{data().location}</gw-text>
          <strong><span class="weather-temperature">{temp(data().current.temperature_2m)}C</span>
            <Show when={data().condition?.[language]}>{condition => <span> · {condition()}</span>}</Show>
          </strong>
        </div>
      </Show>
    </>}</Show>
    <div class="gw-row">
      <Show when={compact && forecast()}><a class="gw-button" data-variant="quiet" data-gw-card-action="" href="/plugins/weather">{t.open}</a></Show>
      <Show when={cityError()} fallback={<button type="button" class="gw-button" disabled={loading()} onClick={() => void refresh()}>{t.refresh}</button>}>
        <a class="gw-button" data-variant="primary" href="/plugins/weather/settings">{t.settings}</a>
      </Show>
      <Show when={!compact && !cityError()}><a class="gw-button" href="/plugins/weather/settings">{t.settings}</a></Show>
      <Show when={forecast()}><small><a href="https://open-meteo.com/">Open-Meteo</a></small></Show>
    </div>
  </div>;
}

export default function WeatherPage(context: PluginContext) {
  return <gw-surface class="weather-page">{WeatherView(context, false)}</gw-surface>;
}

export function NowCard(context: PluginContext) {
  return WeatherView(context, true);
}
