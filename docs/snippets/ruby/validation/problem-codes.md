```ruby
require 'spikard'

# Say what a client does about the `code` member of a problem document.
def next_step(code)
  case code
  when Spikard::ProblemCode::VALIDATION_ERROR then 'correct the listed fields'
  when Spikard::ProblemCode::RATE_LIMITED then 'wait, then send the request again'
  else 'report the failure'
  end
end
```
