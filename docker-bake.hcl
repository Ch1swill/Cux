target "runtime" {
  context = "."
  target  = "runtime"
}

target "app" {
  context = "."
  tags    = ["ch1swill/cux:local"]
}
