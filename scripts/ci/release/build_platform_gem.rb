# frozen_string_literal: true

# Builds a platform gem from the source gemspec and the compiled extensions, one for each Ruby minor version. The gem
# installs without Rust: it has no extension to compile and no Rust sources.
#
# usage: ruby build_platform_gem.rb GEM_PLATFORM GEMSPEC EXTENSIONS_DIR OUTPUT_DIR [RUBY_VERSION...]
#
# EXTENSIONS_DIR holds one directory for each Ruby ABI, such as 3.4.0, with the extension in it. The gem accepts the
# minor versions it holds. With RUBY_VERSIONS, such as 3.3 3.4, the directories must hold exactly those versions.

require 'fileutils'
require 'rubygems/package'

if ARGV.length < 4
  abort('usage: build_platform_gem.rb GEM_PLATFORM GEMSPEC EXTENSIONS_DIR OUTPUT_DIR [RUBY_VERSION...]')
end
platform, gemspec, extensions, output, *expected = ARGV
gemspec, extensions, output = [gemspec, extensions, output].map { |path| File.expand_path(path) }
libraries = Dir.glob(File.join(extensions, '*', 'spikard_rb.{so,bundle}')).sort
abort("no compiled extension under #{extensions}") if libraries.empty?

versions = libraries.map { |path| File.basename(File.dirname(path))[/\A\d+\.\d+/] }
abort("a directory under #{extensions} is not named after a Ruby ABI") if versions.include?(nil)
abort("two extensions for one Ruby version under #{extensions}") if versions.uniq.length != versions.length
puts("found #{libraries.length} extensions, for Ruby #{versions.join(', ')}")
unless expected.empty? || versions.sort == expected.sort
  abort("expected #{expected.length} extensions, for Ruby #{expected.join(', ')}")
end
FileUtils.mkdir_p(output)

oldest, newest = versions.map { |version| Gem::Version.new(version) }.minmax
major, minor = newest.segments

Dir.chdir(File.dirname(gemspec)) do
  spec = Gem::Specification.load(gemspec) or abort("the gemspec does not load: #{gemspec}")
  # ~keep lib/spikard/native.rb looks for the extension in the directory of its Ruby ABI first.
  packaged = libraries.map do |library|
    target = File.join('lib', 'spikard_rb', File.basename(File.dirname(library)), File.basename(library))
    FileUtils.mkdir_p(File.dirname(target))
    FileUtils.cp(library, target)
    target
  end

  spec.platform = Gem::Platform.new(platform)
  spec.extensions = []
  spec.files = spec.files.grep_v(%r{\Aext/}) + packaged
  spec.dependencies.reject! { |dependency| dependency.name == 'rb_sys' || dependency.type == :development }
  spec.required_ruby_version = [">= #{oldest}", "< #{major}.#{minor + 1}.dev"]

  built = Gem::Package.build(spec)
  FileUtils.mv(built, output)
  puts("#{built}: #{spec.files.length} files, Ruby #{spec.required_ruby_version}, #{packaged.length} extensions")
end
