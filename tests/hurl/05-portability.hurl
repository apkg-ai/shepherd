# Portability over the live daemon: export streams an ExportDocument, the
# same bytes import as a new project, and bad uploads import nothing.

POST {{base_url}}/api/v1/projects
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e501
{
  "name": "Portable project"
}
HTTP 201
[Captures]
project: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/goals
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e502
{
  "title": "Travel well"
}
HTTP 201
[Captures]
goal: jsonpath "$.id"

GET {{base_url}}/api/v1/projects/{{project}}/export
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
export: body
[Asserts]
header "Content-Type" == "application/json"
jsonpath "$.version" == "2.0.0"
jsonpath "$.project.id" == "{{project}}"
jsonpath "$.goals[0].id" == "{{goal}}"
jsonpath "$.task_types" count == 7
jsonpath "$.actors" count == 1

POST {{base_url}}/api/v1/imports
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e503
Content-Type: application/json
```
{{export}}
```
HTTP 201
[Captures]
copy: jsonpath "$.project_id"
[Asserts]
header "Content-Type" == "application/json"
jsonpath "$.project_id" != "{{project}}"
jsonpath "$.id_map" count == 12

GET {{base_url}}/api/v1/projects/{{copy}}/goals
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.items" count == 1
jsonpath "$.items[0].title" == "Travel well"
jsonpath "$.items[0].id" != "{{goal}}"

# Same key, same body: the stored result replays.
POST {{base_url}}/api/v1/imports
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e503
Content-Type: application/json
```
{{export}}
```
HTTP 201
[Asserts]
jsonpath "$.project_id" == "{{copy}}"

POST {{base_url}}/api/v1/agents
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e504
{
  "label": "portability-agent"
}
HTTP 201
[Captures]
agent_token: jsonpath "$.token"

GET {{base_url}}/api/v1/projects/{{project}}/export
Authorization: Bearer {{agent_token}}
HTTP 403
[Asserts]
jsonpath "$.code" == "forbidden"

POST {{base_url}}/api/v1/imports
Authorization: Bearer {{agent_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e505
Content-Type: application/json
```
{{export}}
```
HTTP 403
[Asserts]
jsonpath "$.code" == "forbidden"

POST {{base_url}}/api/v1/imports
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e506
Content-Type: text/plain
```
{{export}}
```
HTTP 415
[Asserts]
jsonpath "$.code" == "unsupported_media_type"

POST {{base_url}}/api/v1/imports
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e507
Content-Type: application/json
```
{"version": "2.0.0",
```
HTTP 400
[Asserts]
jsonpath "$.code" == "malformed_request"

POST {{base_url}}/api/v1/imports
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-00000000e508
{
  "version": "1.0.0"
}
HTTP 422
[Asserts]
jsonpath "$.code" == "invalid_import"
jsonpath "$.errors[0].field" == "/version"

# Two projects remain: the original and its one import.
GET {{base_url}}/api/v1/projects
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.items[?(@.name == 'Portable project')]" count == 2
