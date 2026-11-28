import { createSignal, For, onSettled, Show } from "solid-js";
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
    feels: "Ощущается как", wind: "Ветер", ms: "м/с", days: "Прогноз на неделю", rain: "Вероятность осадков",
    loading: "Загружаем прогноз…", refresh: "Обновить", city: "Укажите домашний город в настройках погоды.",
    noMatch: "Город не найден. Проверьте название в настройках.", settings: "Настройки погоды",
    failed: "Не удалось загрузить прогноз.", limited: "Сервис погоды просит повторить запрос позже.",
  },
  en: {
    feels: "Feels like", wind: "Wind", ms: "m/s", days: "Weekly forecast", rain: "Precipitation chance",
    loading: "Loading forecast…", refresh: "Refresh", city: "Choose your home city in Weather settings.",
    noMatch: "City not found. Check the name in settings.", settings: "Weather settings",
    failed: "Could not load the forecast.", limited: "The weather service is busy. Try again later.",
  },
};

function WeatherView(context: PluginContext, compact: boolean) {
  const { language, request } = context;
  const t = copy[language];
  const [forecast, setForecast] = createSignal<Forecast>();
  const [error, setError] = createSignal("");
  const [loading, setLoading] = createSignal(true);
  const cityError = () => ["city_required", "invalid_city", "city_not_found"].includes(error());
  const number = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });
  const temp = (value: number | null) => value == null ? "—" : number.format(Math.round(value)) + "°";
  const weekday = new Intl.DateTimeFormat(language, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short" });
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
        setError(typeof code === "string" ? code : "weather_unavailable");
        setForecast(undefined);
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
    <Show when={forecast()}>{data => <>
      <div class="weather-current">
        <strong class="weather-temperature">{temp(data().current.temperature_2m)}C</strong>
        <div><strong>{data().location}</strong><div>{data().condition?.[language]}</div></div>
      </div>
      <div class="weather-details">
        <Show when={data().current.apparent_temperature != null}><span>{t.feels} {temp(data().current.apparent_temperature)}</span></Show>
        <Show when={data().current.wind_speed_10m != null}><span>{t.wind} {number.format(data().current.wind_speed_10m!)} {t.ms}</span></Show>
      </div>
      <small><time datetime={data().current.time}>{data().current.time.replace("T", " ")}</time> · {data().timezone}</small>
      <Show when={!compact}>
        <h2>{t.days}</h2>
        <ul class="weather-days"><For each={data().days} keyed={day => day.date}>{day => <li>
          <time datetime={day().date}>{weekday.format(new Date(day().date + "T12:00:00Z"))}</time>
          <span>{day().condition?.[language] ?? "—"}</span>
          <strong>{temp(day().low_c)} / {temp(day().high_c)}</strong>
          <small>{t.rain} {day().precipitation_chance_pct ?? "—"}{day().precipitation_chance_pct == null ? "" : "%"}</small>
        </li>}</For></ul>
      </Show>
      <small><a href="https://open-meteo.com/">Open-Meteo</a></small>
    </>}</Show>
    <div role="status"><Show when={loading()}>{t.loading}</Show>
      <Show when={!loading() && error()}>{cityError() ? (error() === "city_required" ? t.city : t.noMatch)
        : error() === "rate_limited" ? t.limited : t.failed}</Show>
    </div>
    <div class="gw-row">
      <Show when={cityError()} fallback={<button type="button" class="gw-button" disabled={loading()} onClick={() => void refresh()}>{t.refresh}</button>}>
        <a class="gw-button" href="/plugins/weather/settings">{t.settings}</a>
      </Show>
    </div>
  </div>;
}

export default function WeatherPage(context: PluginContext) {
  return <div class="weather-page">{WeatherView(context, false)}</div>;
}

export function NowCard(context: PluginContext) {
  return WeatherView(context, true);
}
