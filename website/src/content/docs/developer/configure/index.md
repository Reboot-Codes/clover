---
title: Make Clover Configurable
---

Although [Spanner](/user/config) has been designed to work on as many platforms as possible, you may find yourself in a positition where you need to configure clover from a platform where running a flutter app isn't reasonable or down right feasable. Or, you want to automate/integrate configuration and monitoring outside of a direct user-interface.

Spanner is based on the CarbonSteel library which composes all management and monitoring structures and protocols to be used over the Zenoh mesh. It's been made available for anyone to compose into their own "Configurator".
