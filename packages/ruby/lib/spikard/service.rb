# frozen_string_literal: true

# ~keep alef's service template for Ruby writes verb methods that raise NameError, so this repository
# ~keep owns this path (`[workspace.ownership]` in alef.toml). `Spikard::App` is defined in app.rb only.
require_relative "app"
