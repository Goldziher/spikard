# frozen_string_literal: true

# Builds a platform gem from the source gemspec and one compiled extension. The gem installs without Rust: it has no
# extension to compile and no Rust sources.
#
# usage: ruby build_platform_gem.rb GEM_PLATFORM GEMSPEC EXTENSION OUTPUT_DIR
#
# Run it with the Ruby the extension was compiled for: the gem accepts that minor version only.

require 'fileutils'
require 'rbconfig'
require 'rubygems/package'

abort('usage: build_platform_gem.rb GEM_PLATFORM GEMSPEC EXTENSION OUTPUT_DIR') unless ARGV.length == 4
platform, gemspec, extension, output = ARGV
gemspec, extension, output = [gemspec, extension, output].map { |path| File.expand_path(path) }
abort("the compiled extension does not exist: #{extension}") unless File.file?(extension)
FileUtils.mkdir_p(output)

abi = RbConfig::CONFIG.fetch('ruby_version')
major, minor = RUBY_VERSION.split('.').map(&:to_i)

Dir.chdir(File.dirname(gemspec)) do
  spec = Gem::Specification.load(gemspec) or abort("the gemspec does not load: #{gemspec}")
  # ~keep lib/spikard/native.rb looks for the extension in this directory first.
  library = File.join('lib', 'spikard_rb', abi, File.basename(extension))
  FileUtils.mkdir_p(File.dirname(library))
  FileUtils.cp(extension, library)

  spec.platform = Gem::Platform.new(platform)
  spec.extensions = []
  spec.files = spec.files.grep_v(%r{\Aext/}) + [library]
  spec.dependencies.reject! { |dependency| dependency.name == 'rb_sys' || dependency.type == :development }
  spec.required_ruby_version = [">= #{major}.#{minor}", "< #{major}.#{minor + 1}.dev"]

  built = Gem::Package.build(spec)
  FileUtils.mv(built, output)
  puts("#{built}: #{spec.files.length} files, Ruby #{spec.required_ruby_version}, extension #{library}")
end
