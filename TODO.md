what is going on

subscribe client it made now, see notes above it.
anext is i need to make it so that when a client calls 
mkdir, it actually gets sent to the server, right now I only 
make the request and never send it

client ids are now assigned, although everytime something happens that
id needs to be sent to make sure the change isnt sent back to the server

now clients should not broadcast to each other, ready to test for mkdir


THINGS I WILL HAVE TO TEST

- changing permissions (make sure this actually works on standard fs)
- links
- symlinks
- unlinking
- renaming

- writing to a file although this will be later


trying to work on sending a snapshot of the file, 
the proto file should be all set so now it is calling 
it, and sending the correct stuff to the client
