# Weather

Upload `weather-linux-aarch64.tar.gz` in the Mini 3 panel under **Plugins**. Open **Weather → Settings** and enter your home city, for example `Minsk, BY`. To narrow the search, add a two-letter country code after a comma. The panel shows the resolved location and the local forecast time.

**Now** shows the current temperature, apparent temperature, conditions and wind. Open **Weather** for daily lows, highs and precipitation probabilities. The plugin reuses the most recent city's forecast for ten minutes.

With a tool-capable assistant, ask “Will it rain tomorrow?” or “Какая погода в Бресте?” A city in a voice request overrides the home city for that request.

Data comes from the [Open-Meteo Forecast API](https://open-meteo.com/en/docs) and [Geocoding API](https://open-meteo.com/en/docs/geocoding-api). The plugin uses their public non-commercial endpoints without an API key.
