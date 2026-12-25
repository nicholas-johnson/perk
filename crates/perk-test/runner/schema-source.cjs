// Run node schema-source.cjs > schema.json after changing the vocabulary.
const str = { type: 'string', minLength: 1 },
  bool = { type: 'boolean' };
const object = (properties, required = []) => ({
  type: 'object',
  additionalProperties: false,
  properties,
  required,
});
const choices = (names) => ({ oneOf: names.map((name) => ({ required: [name] })) });
const locators = {
  selector: str,
  label: str,
  button: str,
  heading: str,
  role: str,
  testId: str,
  link: str,
  placeholder: str,
};
function target(properties = {}, required = [], assertion = false) {
  const keys = Object.keys(locators);
  const schema = object(
    { ...locators, name: str, level: { type: 'integer', minimum: 1, maximum: 6 }, text: str, ...properties },
    required,
  );
  schema.dependencies = { name: ['role'], level: ['role'] };
  if (assertion) {
    schema.allOf = [
      { anyOf: [...keys, 'text'].map((key) => ({ required: [key] })) },
      {
        anyOf: ['text', 'heading', 'link', 'button', ...Object.keys(properties)].map((key) => ({
          required: [key],
        })),
      },
      {
        oneOf: [
          ...keys.map((k) => ({ required: [k] })),
          { not: { anyOf: keys.map((k) => ({ required: [k] })) } },
        ],
      },
    ];
  } else Object.assign(schema, choices([...keys, 'text']));
  return schema;
}
const commands = {
  goto: str,
  click: target(),
  fill: target({ value: { type: 'string' }, nativeErase: { type: 'integer', minimum: 0 } }, ['value']),
  press: { anyOf: [str, target({ key: str }, ['key'])] },
  select: target({ value: str }, ['value']),
  offline: bool,
  accessibility: { const: true },
  check: target(),
  uncheck: target(),
  hover: target(),
  expect: {
    anyOf: [
      object({ url: str }, ['url']),
      target(
        {
          visible: bool,
          enabled: bool,
          disabled: bool,
          checked: bool,
          focused: bool,
          accessibleName: str,
          value: { type: 'string' },
          count: { type: 'integer', minimum: 0 },
        },
        [],
        true,
      ),
    ],
  },
  screenshot: { type: 'string', pattern: '^[a-zA-Z0-9_-]+[.]png$' },
};
const response = object({
  delay: { type: 'integer', minimum: 0 },
  abort: bool,
  status: { type: 'integer', minimum: 100, maximum: 599 },
  body: { type: 'string' },
  contentType: str,
  json: {},
});
const routes = { type: 'object', additionalProperties: response };
const dimension = { type: 'integer', minimum: 1 };
const aliases = { type: 'object', additionalProperties: str };
const schema = object(
  {
    name: str,
    native: object({ ios: aliases, android: aliases }),
    fixtures: object({
      user: str,
      time: str,
      offline: bool,
      viewport: object({ width: dimension, height: dimension }, ['width', 'height']),
    }),
    mock: object({ actions: routes, requests: routes }),
    steps: { type: 'array', minItems: 1, items: { ...object(commands), minProperties: 1, maxProperties: 1 } },
  },
  ['name', 'steps'],
);
console.log(JSON.stringify({ $schema: 'http://json-schema.org/draft-07/schema#', ...schema }, null, 2));
