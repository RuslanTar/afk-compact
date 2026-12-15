// GEN by tools/fixtures-gen from tests/fixtures. Do not edit; edit the fixtures and run tools/fixtures-gen.
// settings/rulings-pages-values.json: how every reader takes a rulings_pages value (true, false or the default)
export type RulingsPagesValue = { value: unknown; reads: boolean | 'default'; why: string }
export const RULINGS_PAGES_VALUES: readonly RulingsPagesValue[] = [
 {
  "value": true,
  "reads": true,
  "why": "a JSON boolean"
 },
 {
  "value": false,
  "reads": false,
  "why": "a JSON boolean"
 },
 {
  "value": 1,
  "reads": true,
  "why": "a JSON number"
 },
 {
  "value": 0,
  "reads": false,
  "why": "a JSON number"
 },
 {
  "value": 2,
  "reads": "default",
  "why": "another number"
 },
 {
  "value": "true",
  "reads": true,
  "why": "the picker's word"
 },
 {
  "value": "false",
  "reads": false,
  "why": "the picker's word"
 },
 {
  "value": "True",
  "reads": true,
  "why": "any case"
 },
 {
  "value": "FALSE",
  "reads": false,
  "why": "any case"
 },
 {
  "value": "False",
  "reads": false,
  "why": "any case"
 },
 {
  "value": "1",
  "reads": true,
  "why": "a digit"
 },
 {
  "value": "0",
  "reads": false,
  "why": "a digit"
 },
 {
  "value": "yes",
  "reads": true,
  "why": "a word"
 },
 {
  "value": "no",
  "reads": false,
  "why": "a word"
 },
 {
  "value": "On",
  "reads": true,
  "why": "a word, any case"
 },
 {
  "value": "off",
  "reads": false,
  "why": "a word"
 },
 {
  "value": "OFF",
  "reads": false,
  "why": "a word, any case"
 },
 {
  "value": "",
  "reads": "default",
  "why": "empty is unset"
 },
 {
  "value": "${user_config.rulings_pages}",
  "reads": "default",
  "why": "an unfilled placeholder is unset"
 },
 {
  "value": "maybe",
  "reads": "default",
  "why": "an unknown word"
 },
 {
  "value": " false",
  "reads": "default",
  "why": "no blank is trimmed"
 },
 {
  "value": "disabled",
  "reads": "default",
  "why": "an unknown word"
 }
]
