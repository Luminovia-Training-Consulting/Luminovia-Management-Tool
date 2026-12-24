use serde::Serialize;

const TS: &str = include_str!("templates/client.ts.txt");
const PY: &str = include_str!("templates/client.py.txt");

const TS_PATH_INPUT: &str = "  path?: Readonly<Record<string, string>>;\n";
const TS_PATH_CODE: &str = r#"  const parameters: readonly string[] = "pathParameters" in operation ? operation.pathParameters : [];
  const supplied = input.path ?? {};
  for (const name of Object.keys(supplied))
    if (!parameters.includes(name)) throw new Error("Undocumented path parameter: " + name);
  const path = operation.path.replace(/\{([a-zA-Z_][a-zA-Z0-9_]*)\}/g, (_, name: string) => {
    const value = Object.hasOwn(supplied, name) ? supplied[name] : undefined;
    if (typeof value !== "string" || !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value))
      throw new Error("A UUID path parameter is required: " + name);
    return value;
  });
"#;
const PY_PATH_INPUT: &str = "path_params=None, ";
const PY_PATH_CODE: &str = r#"    parameters = operation.get("pathParameters", ())
    supplied = {} if path_params is None else path_params
    if not isinstance(supplied, dict) or any(name not in parameters for name in supplied):
        raise ValueError("Undocumented path parameter.")
    def substitute(match):
        name = match.group(1)
        value = supplied.get(name)
        if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value, re.IGNORECASE):
            raise ValueError("A UUID path parameter is required: " + name)
        return value
    path = re.sub(r"\{([a-zA-Z_][a-zA-Z0-9_]*)\}", substitute, operation["path"])
"#;

pub(super) fn render(
    identity: &impl Serialize,
    operations: &impl Serialize,
    paths: bool,
) -> Option<[String; 2]> {
    let identity_json = serde_json::to_string_pretty(identity).ok()?;
    let operations_json = serde_json::to_string_pretty(operations).ok()?;
    let ts = TS
        .replace("@@PATH_INPUT@@", if paths { TS_PATH_INPUT } else { "" })
        .replace("@@PATH_CODE@@", if paths { TS_PATH_CODE } else { "" })
        .replace(
            "@@OPERATION_PATH@@",
            if paths { "path" } else { "operation.path" },
        );
    let python = PY
        .replace("@@PATH_INPUT@@", if paths { PY_PATH_INPUT } else { "" })
        .replace("@@PATH_CODE@@", if paths { PY_PATH_CODE } else { "" })
        .replace(
            "@@OPERATION_PATH@@",
            if paths { "path" } else { "operation[\"path\"]" },
        );
    let py_identity = serde_json::to_string(&serde_json::to_string(identity).ok()?).ok()?;
    let py_operations = serde_json::to_string(&serde_json::to_string(operations).ok()?).ok()?;
    Some([
        format!(
            "// Generated from this Academy's OpenAPI document.\nexport const installation = {identity_json} as const;\nexport const operations = {operations_json} as const;\n\n{ts}"
        ),
        format!(
            "\"\"\"Generated from this Academy's OpenAPI document.\"\"\"\n\n{python}\n\nINSTALLATION = json.loads({py_identity})\nOPERATIONS = json.loads({py_operations})\n"
        ),
    ])
}
