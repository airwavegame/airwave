# Getting Started

See [our website](https://arwv.cc) for details on the game.

**Notice: These docs are in progress and may be incomplete. If you have any questions or feedback, please let me (@thedevbird) know in our [Discord server](https://arwv.cc/discord). Fixes are welcome on [GitHub](https://arwv.cc/github).**

## Installation

Download the latest release of Airwave from our Itch page: [https://arwv.cc/itch](https://arwv.cc/itch).

Once downloaded, simply extract the archive (`zip` for Windows and `.tar.gz` for Linux) and enter the `airwave-*` folder that is extracted.

### Building from source

Airwave is open source under the [GNU AGPLv3](https://arwv.cc/github/blob/main/LICENSE). See the [GitHub repo](https://arwv.cc/github) for the source code and build instructions.

## Running Airwave

In the `airwave-*` folder, you'll see the `airwave` (or `airwave.exe`) executable. Run that to open the launcher.

The launcher will manage the client and the server automatically for singleplayer, multiplayer, and more. You can also add your OpenAI API key here to enable voice mode (see [Voice Mode](#voice-mode) for more details).

![launcher](./images/launcher.png)

## Voice Mode

Airwave provides two modes of interacting with aircraft: **text mode** (shorthand) and **voice mode**. Text mode is **always enabled**; you can find our syntax guide [here](./reference/commands.md)

Voice mode is a feature that allows you to use your voice to command aircraft. It's disabled by default as it requires an OpenAI API key.

To enable voice mode, you'll need to add your OpenAI API key in the launcher.

![launcher](./images/launcher-api-key.png)

Once you've added your API key, simply restart the client and voice mode will be enabled.

### Getting an OpenAI API key

If you don't have an OpenAI API key, you can get one by creating an account at [https://platform.openai.com/login](https://platform.openai.com/login).

Once you've created an account, you can get your API key at [https://platform.openai.com/api-keys](https://platform.openai.com/api-keys). If you choose restricted permissions (recommended), make sure to set `Model capabilities > Responses` to `Write` and `Model capabilities > Chat completions` to `Request`.

_(check out this [other guide](https://developer.puter.com/tutorials/how-to-get-openai-api-key/) if you're confused)_

Then, add your API key in the launcher as shown [above](#voice-mode).

### Do I need a credit card?

No, not by default. OpenAI gives new accounts $5 in free credits with no credit card required, though they do expire after 3 months. Once the free credits expire, you will need to link a credit card to top-up your account.

### Cost & Usage

If you're worried about cost, don't be! Regular usage equates to pennies (literally). In our experience, playing the game with two people both using the same API key, we collectively used a total of 3 cents in usage for the full two-hours of gameplay, so it's incredibly cheap to use.

Airwave only uses text completions from OpenAI and does not use expensive thinking/reasoning models, audio generation or transcription, or any other more expensive offerings from OpenAI. Just cheap LLM completions with `gpt-4o-mini`.

## Troubleshooting & Help

If you run into any issues with installation or running Airwave, please reach out to me in our [Discord](https://arwv.cc/discord) server, open an [issue on GitHub](https://arwv.cc/github/issues), or email us at [contact@airwavegame.com](mailto:contact@airwavegame.com).
