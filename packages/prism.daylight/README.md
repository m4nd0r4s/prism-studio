# prism.daylight

A day that passes. Put `DayClock` on the scene's directional light: it is the sun by day and the moon by night, and the ambient light follows. Put `NightLamp` beside a `PointLight` or `SpotLight` and it burns from dusk to dawn; put `NightOnly` on what only the night has (a lit window, a beam).

Gobo: `day::hour()`, `day::set_hour(h)`, `day::set_rate(hours_per_second)`, `day::night()` (0 by day, 1 by night).
