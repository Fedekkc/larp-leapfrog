# larp-leapfrog 3: el simulador de memoria (histórico)

**Retirado en 3.1.11-leapfrog3.4.** Modelaba el reclaim de upstream (borrado por él mismo en 3.1.10) y el squeeze, el reclaim y la reserva del fork
(borrados acá en 3.4). Sin esos mecanismos sus tablas no describen a esta versión: no citarlas para decidir nada sobre 3.1.11.

Todo está en el commit `fe035769a8b72d331e8affe4c6fcb4be99ee8570` (rama `v3-319-int`): `tools/leapfrog3/sim/` (con la traza `trace_rx6600.csv`) y las tablas en
este mismo archivo. Para verlas: `git show fe035769:docs/LEAPFROG3-SIM.md`.

Lo que sigue sirviendo son las mediciones de las que salía (MEDIDO, RX 6600 de 8 GB):

| Qué | Cuánto |
|---|---|
| Budget de DXGI | 6467–6646 MiB |
| Libre bajo el budget, mediana (3.1.1) | 86 MiB |
| Crecimiento en 5 s, p95 / p99 | 84 / 267 MiB |
| Rayos sin `RT=min` | 160 → 986 MiB, más 42 → 246 de triángulos |
| Rayos con `RT=min` | 774 al empezar, 350–580 después |
| Heaps de buffers | 1584–2188 MiB |
| Sacado por Windows que no volvió (40 min, 3.2 sobre 3.1.6, reclaim apagado) | 450–513 MiB desde el minuto 13 |
