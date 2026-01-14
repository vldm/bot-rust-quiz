#!/bin/bash
# This script configures your bot to receive ChatMember updates

if [ -z "$TELOXIDE_TOKEN" ]; then
    echo "Error: TELOXIDE_TOKEN environment variable is not set"
    echo "Please set it with: export TELOXIDE_TOKEN='your_bot_token'"
    exit 1
fi

echo "Configuring bot to receive ChatMember updates..."

curl -X POST "https://api.telegram.org/bot${TELOXIDE_TOKEN}/setWebhook" \
  -H "Content-Type: application/json" \
  -d '{
    "url": "",
    "allowed_updates": ["chat_member"]
  }'

echo ""
echo "Done! Your bot will now receive ChatMember updates."
echo "Note: This clears any webhook and tells Telegram to send chat_member updates during polling."
