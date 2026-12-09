-- Enable OpenAI image generation and editing wire formats for existing
-- OpenAI-chat-capable providers so upgrading does not break /v1/images/* with 503.
-- Providers can still explicitly disable image formats afterward in the dashboard or API.

UPDATE providers
SET formats = json_insert(formats, '$[#]', 'openai-image-generation')
WHERE json_valid(formats)
  AND json_type(formats) = 'array'
  AND EXISTS (SELECT 1 FROM json_each(providers.formats) WHERE value = 'openai-chat')
  AND NOT EXISTS (SELECT 1 FROM json_each(providers.formats) WHERE value = 'openai-image-generation');

UPDATE providers
SET formats = json_insert(formats, '$[#]', 'openai-image-edit')
WHERE json_valid(formats)
  AND json_type(formats) = 'array'
  AND EXISTS (SELECT 1 FROM json_each(providers.formats) WHERE value = 'openai-chat')
  AND NOT EXISTS (SELECT 1 FROM json_each(providers.formats) WHERE value = 'openai-image-edit');
