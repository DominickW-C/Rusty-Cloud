what is going on

so instead of sending the exact call to the client, it sends a 
"wrapper" which prevent the client from having to do anything
relating to networking. i will have to implement this though
so that the client gets the wrapper, reads what it was, and 
calls the correct core method. also go through and add all
need core methods
