# OpenAPI and interactive documentation

- Runtime OpenAPI 3.1 document: `GET http://<server>:8080/api/v1/openapi.json`
- Self-contained HTML reference (no external CDN): `GET http://<server>:8080/api/v1/docs`
- Existing OpenAI-compatible surface spec: `GET http://<server>:8080/openapi.json`

The Server Edition document lists every `/api/v1/*` path required by the
project, including chat/gpu, chat/cpu, images, system, agents, files, code,
battery, tools and the WebSocket battery stream. Authentication is HTTP bearer
(`Authorization: Bearer <token>`); `POST /api/auth/login` and `POST /api/auth/setup`
are the public auth endpoints.
